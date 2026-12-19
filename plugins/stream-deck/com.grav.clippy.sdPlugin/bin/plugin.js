"use strict";

// Clippy — Elgato Stream Deck Plugin (Zero-dependency Node.js 20 runtime)
// Talks directly to Clippy Background's local HTTP IPC server on 127.0.0.1:47821.

const net = require("node:net");
const crypto = require("node:crypto");
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

function readClippyToken() {
  try {
    const appData = process.env.APPDATA;
    if (!appData) return null;
    const tokPath = path.join(appData, "Clippy", "Clippy", "data", "ipc.token");
    const raw = fs.readFileSync(tokPath, "utf8").trim();
    return raw.length >= 32 ? raw : null;
  } catch {
    return null;
  }
}

const CLIPPY_HOST = "127.0.0.1";
const CLIPPY_PORT = 47821;
const ACTION_SAVE_CLIP = "com.grav.clippy.save-clip";
const ACTION_RECORD_TOGGLE = "com.grav.clippy.record-toggle";
const ACTION_TAKE_SCREENSHOT = "com.grav.clippy.take-screenshot";
const ACTION_ADD_BOOKMARK = "com.grav.clippy.add-bookmark";

function parseArgs(argv) {
  const out = {};
  for (let i = 2; i < argv.length - 1; i++) {
    if (argv[i].startsWith("-")) {
      out[argv[i].slice(1)] = argv[i + 1];
      i++;
    }
  }
  return out;
}

// Minimal, spec-compliant RFC 6455 WebSocket client over node:net (works across all Node 20 builds)
class MiniWebSocket {
  constructor(port, onMessage, onOpen, onClose) {
    this.onMessage = onMessage;
    this.onOpen = onOpen;
    this.onClose = onClose;
    this.buf = Buffer.alloc(0);
    this.upgraded = false;
    this.fragments = [];

    this.socket = net.createConnection({ host: "127.0.0.1", port }, () => {
      const key = crypto.randomBytes(16).toString("base64");
      const req = [
        "GET / HTTP/1.1",
        `Host: 127.0.0.1:${port}`,
        "Upgrade: websocket",
        "Connection: Upgrade",
        `Sec-WebSocket-Key: ${key}`,
        "Sec-WebSocket-Version: 13",
        "",
        "",
      ].join("\r\n");
      this.socket.write(req);
    });

    this.socket.on("data", (chunk) => this._onData(chunk));
    this.socket.on("close", () => this.onClose && this.onClose());
    this.socket.on("error", () => {});
  }

  sendJson(obj) {
    this.sendFrame(0x1, Buffer.from(JSON.stringify(obj), "utf8"));
  }

  sendFrame(opcode, payload) {
    if (!this.upgraded || this.socket.destroyed) return;
    const len = payload.length;
    const mask = crypto.randomBytes(4);
    let header;
    if (len < 126) {
      header = Buffer.alloc(2);
      header[0] = 0x80 | opcode;
      header[1] = 0x80 | len;
    } else if (len < 65536) {
      header = Buffer.alloc(4);
      header[0] = 0x80 | opcode;
      header[1] = 0x80 | 126;
      header.writeUInt16BE(len, 2);
    } else {
      header = Buffer.alloc(10);
      header[0] = 0x80 | opcode;
      header[1] = 0x80 | 127;
      header.writeBigUInt64BE(BigInt(len), 2);
    }
    const masked = Buffer.allocUnsafe(len);
    for (let i = 0; i < len; i++) {
      masked[i] = payload[i] ^ mask[i & 3];
    }
    this.socket.write(Buffer.concat([header, mask, masked]));
  }

  _onData(chunk) {
    this.buf = Buffer.concat([this.buf, chunk]);
    if (!this.upgraded) {
      const idx = this.buf.indexOf("\r\n\r\n");
      if (idx === -1) return;
      this.buf = this.buf.subarray(idx + 4);
      this.upgraded = true;
      if (this.onOpen) this.onOpen();
    }
    this._drainFrames();
  }

  _drainFrames() {
    while (this.buf.length >= 2) {
      const b0 = this.buf[0];
      const b1 = this.buf[1];
      const fin = (b0 & 0x80) !== 0;
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let payloadLen = b1 & 0x7f;
      let offset = 2;

      if (payloadLen === 126) {
        if (this.buf.length < 4) return;
        payloadLen = this.buf.readUInt16BE(2);
        offset = 4;
      } else if (payloadLen === 127) {
        if (this.buf.length < 10) return;
        payloadLen = Number(this.buf.readBigUInt64BE(2));
        offset = 10;
      }

      const maskLen = masked ? 4 : 0;
      if (this.buf.length < offset + maskLen + payloadLen) return;

      const maskKey = masked ? this.buf.subarray(offset, offset + 4) : null;
      const raw = Buffer.from(
        this.buf.subarray(offset + maskLen, offset + maskLen + payloadLen)
      );
      this.buf = this.buf.subarray(offset + maskLen + payloadLen);

      if (maskKey) {
        for (let i = 0; i < raw.length; i++) {
          raw[i] ^= maskKey[i & 3];
        }
      }

      if (opcode === 0x8) {
        this.socket.end();
        return;
      }
      if (opcode === 0x9) {
        this.sendFrame(0xa, raw);
        continue;
      }
      if (opcode === 0xa) continue;

      if (opcode === 0x1 || opcode === 0x2) {
        this.fragments = [raw];
      } else if (opcode === 0x0) {
        this.fragments.push(raw);
      }

      if (fin && this.fragments.length > 0) {
        const text = Buffer.concat(this.fragments).toString("utf8");
        this.fragments = [];
        try {
          const msg = JSON.parse(text);
          if (this.onMessage) this.onMessage(msg);
        } catch {
          // ignore malformed messages
        }
      }
    }
  }
}

function clippyRequest(method, reqPath, bodyObj) {
  return new Promise((resolve, reject) => {
    const payload = bodyObj ? JSON.stringify(bodyObj) : null;
    const headers = payload
      ? {
          "Content-Type": "application/json",
          "Content-Length": Buffer.byteLength(payload),
        }
      : {};
    const token = readClippyToken();
    if (token) {
      headers["X-Clippy-Token"] = token;
    }
    const req = http.request(
      {
        host: CLIPPY_HOST,
        port: CLIPPY_PORT,
        path: reqPath,
        method,
        timeout: 1800,
        headers,
      },
      (res) => {
        let data = "";
        res.on("data", (c) => (data += c));
        res.on("end", () => {
          if (res.statusCode >= 200 && res.statusCode < 300) {
            try {
              resolve(JSON.parse(data || "{}"));
            } catch {
              resolve({});
            }
          } else {
            reject(new Error(`HTTP ${res.statusCode}`));
          }
        });
      }
    );
    req.on("timeout", () => {
      req.destroy(new Error("timeout"));
    });
    req.on("error", reject);
    if (payload) req.write(payload);
    req.end();
  });
}

function formatTimer(secs) {
  const s = Math.max(0, Math.floor(secs || 0));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
}

const args = parseArgs(process.argv);
const port = Number(args.port);
const pluginUUID = args.pluginUUID;
const registerEvent = args.registerEvent;

if (!port || !pluginUUID || !registerEvent) {
  process.exit(1);
}

// Track active Record Toggle keys so we can live-update their state & timer
const recordContexts = new Set();
let pollTimer = null;

const ws = new MiniWebSocket(
  port,
  async (msg) => {
    const { event, action, context } = msg;

    if (event === "willAppear") {
      if (action === ACTION_RECORD_TOGGLE) {
        recordContexts.add(context);
        syncRecordButtons();
      }
    } else if (event === "willDisappear") {
      recordContexts.delete(context);
    } else if (event === "keyDown") {
      if (action === ACTION_SAVE_CLIP) {
        try {
          await clippyRequest("POST", "/command", { type: "save_clip" });
          ws.sendJson({ event: "showOk", context });
        } catch {
          ws.sendJson({ event: "showAlert", context });
        }
      } else if (action === ACTION_RECORD_TOGGLE) {
        try {
          await clippyRequest("POST", "/command", {
            type: "toggle_long_recording",
          });
          setTimeout(syncRecordButtons, 180);
        } catch {
          ws.sendJson({ event: "showAlert", context });
        }
      } else if (action === ACTION_TAKE_SCREENSHOT) {
        try {
          await clippyRequest("POST", "/command", {
            type: "take_screenshot",
          });
          ws.sendJson({ event: "showOk", context });
        } catch {
          ws.sendJson({ event: "showAlert", context });
        }
      } else if (action === ACTION_ADD_BOOKMARK) {
        try {
          await clippyRequest("POST", "/command", {
            type: "add_bookmark",
          });
          ws.sendJson({ event: "showOk", context });
        } catch {
          ws.sendJson({ event: "showAlert", context });
        }
      }
    }
  },
  () => {
    ws.sendJson({ event: registerEvent, uuid: pluginUUID });
    pollTimer = setInterval(syncRecordButtons, 1000);
  },
  () => {
    if (pollTimer) clearInterval(pollTimer);
    process.exit(0);
  }
);

async function syncRecordButtons() {
  if (recordContexts.size === 0) return;
  try {
    const status = await clippyRequest("GET", "/status");
    const isRec = Boolean(status.long_recording);
    const title = isRec ? formatTimer(status.long_recording_secs) : "Record";
    const state = isRec ? 1 : 0;
    for (const context of recordContexts) {
      ws.sendJson({ event: "setState", context, payload: { state } });
      ws.sendJson({ event: "setTitle", context, payload: { title, target: 0 } });
    }
  } catch {
    for (const context of recordContexts) {
      ws.sendJson({ event: "setState", context, payload: { state: 0 } });
      ws.sendJson({
        event: "setTitle",
        context,
        payload: { title: "Offline", target: 0 },
      });
    }
  }
}
