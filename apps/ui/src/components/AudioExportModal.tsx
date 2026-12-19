import { useEffect, useState } from "react";
import { Copy, Download, Headphones, Loader2, Music, X } from "lucide-react";
import { api, formatBytes, formatDuration } from "../api";
import type { AudioExportFormat, AudioTrackMeta, ClipEdits, ClipRecord } from "../types";

interface AudioExportModalProps {
  open: boolean;
  clip: ClipRecord;
  edits: ClipEdits;
  tracks: AudioTrackMeta[];
  trimmedDuration: number;
  speed: number;
  audioFade: boolean;
  defaultExportDir?: string;
  onClose: () => void;
  onNotify: (msg: string) => void;
}

const FORMATS: {
  id: AudioExportFormat;
  label: string;
  desc: string;
  badge?: string;
}[] = [
  { id: "mp3", label: "MP3", desc: "320 kbps · Plays everywhere", badge: "Best" },
  { id: "ogg", label: "OGG", desc: "Compact · Discord & web" },
  { id: "wav", label: "WAV", desc: "Uncompressed lossless" },
  { id: "m4a", label: "M4A", desc: "256 kbps AAC" },
  { id: "flac", label: "FLAC", desc: "Compressed lossless" },
];

export function AudioExportModal({
  open,
  clip,
  edits,
  tracks,
  trimmedDuration,
  speed,
  audioFade,
  defaultExportDir,
  onClose,
  onNotify,
}: AudioExportModalProps) {
  const [format, setFormat] = useState<AudioExportFormat>("mp3");
  const [selectedTrackId, setSelectedTrackId] = useState<string>("__mix__");
  const [busy, setBusy] = useState<"save" | "copy" | null>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !busy) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, busy, onClose]);

  if (!open) return null;

  const isolatedTracks = tracks.filter((t) => t.kind !== "mix");

  const runExport = async (copyToClipboard: boolean) => {
    setBusy(copyToClipboard ? "copy" : "save");
    try {
      const trackId = selectedTrackId === "__mix__" ? null : selectedTrackId;
      let outputPath: string | null = null;
      if (!copyToClipboard) {
        const safeBase =
          clip.title
            .replace(/[^a-zA-Z0-9 _-]/g, "_")
            .trim()
            .replace(/\s+/g, "_") || "clip";
        const trackObj = trackId ? isolatedTracks.find((t) => t.id === trackId) : null;
        const suffix = trackObj
          ? trackObj.label.replace(/[^a-zA-Z0-9_-]/g, "_")
          : "audio";
        const fileName = `${safeBase}_${suffix}.${format}`;
        const defaultPath = defaultExportDir
          ? `${defaultExportDir.replace(/[\\/]+$/, "")}\\${fileName}`
          : fileName;
        const picked = await api.pickAudioExportPath(defaultPath, format);
        if (!picked) {
          setBusy(null);
          return;
        }
        outputPath = picked;
      }

      const res = await api.exportClipAudio(clip.id, edits, {
        format,
        track_id: trackId,
        speed,
        fade_in_secs: audioFade ? 0.5 : 0,
        fade_out_secs: audioFade ? 0.8 : 0,
        copy_to_clipboard: copyToClipboard,
        output_path: outputPath,
      });

      if (copyToClipboard) {
        onNotify(
          `Copied ${format.toUpperCase()} audio (${formatBytes(res.file_size_bytes)}) to clipboard`
        );
      } else {
        onNotify(
          `Saved ${format.toUpperCase()} audio (${formatBytes(res.file_size_bytes)})`
        );
      }
      onClose();
    } catch (e) {
      onNotify(`Audio export failed: ${String(e)}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <div
      onClick={() => !busy && onClose()}
      className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Export audio"
        onClick={(e) => e.stopPropagation()}
        className="animate-panel-in w-full max-w-md rounded-xl bg-surface-2 border border-white/[0.08] shadow-2xl shadow-black/60 overflow-hidden"
      >
        <div className="px-5 py-4 border-b border-white/[0.06] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-surface-1 text-zinc-200 flex items-center justify-center">
              <Music className="w-4 h-4" />
            </div>
            <div>
              <h3 className="text-sm font-bold text-white tracking-tight">
                Export Audio
              </h3>
              <p className="text-[11px] text-zinc-400 tabular-nums">
                Applies your trim, cuts, speed, and fades ({formatDuration(trimmedDuration / speed)})
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={busy !== null}
            onClick={onClose}
            className="p-1.5 rounded-md text-zinc-400 hover:text-white hover:bg-surface-3 transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4">
          {/* Audio Channel / Track Selection */}
          <div className="space-y-2">
            <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Audio Channel
            </div>
            <div className="space-y-1.5 max-h-44 overflow-y-auto">
              <button
                type="button"
                onClick={() => setSelectedTrackId("__mix__")}
                className={`w-full px-3 py-2.5 rounded-lg text-left flex items-center justify-between transition-colors ${
                  selectedTrackId === "__mix__"
                    ? "bg-accent text-white"
                    : "bg-surface-1 hover:bg-surface-3 text-zinc-200"
                }`}
              >
                <div className="flex items-center gap-2.5 min-w-0">
                  <Headphones className="w-3.5 h-3.5 shrink-0 opacity-85" />
                  <div className="min-w-0">
                    <div className="text-xs font-semibold truncate">
                      Current Mixer Balance
                    </div>
                    <div
                      className={`text-[10px] ${
                        selectedTrackId === "__mix__" ? "text-white/80" : "text-zinc-400"
                      }`}
                    >
                      Exports all unmuted channels at your mixer levels
                    </div>
                  </div>
                </div>
              </button>

              {isolatedTracks.map((t) => {
                const active = selectedTrackId === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => setSelectedTrackId(t.id)}
                    className={`w-full px-3 py-2 rounded-lg text-left flex items-center justify-between transition-colors ${
                      active
                        ? "bg-accent text-white"
                        : "bg-surface-1 hover:bg-surface-3 text-zinc-200"
                    }`}
                  >
                    <span className="text-xs font-semibold truncate">{t.label}</span>
                    <span
                      className={`text-[10px] uppercase tracking-wider font-mono ${
                        active ? "text-white/80" : "text-zinc-500"
                      }`}
                    >
                      {t.kind}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Format Picker */}
          <div className="space-y-2">
            <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
              Format
            </div>
            <div className="grid grid-cols-5 gap-1 p-1 rounded-md bg-surface-0">
              {FORMATS.map((f) => {
                const active = format === f.id;
                return (
                  <button
                    key={f.id}
                    type="button"
                    onClick={() => setFormat(f.id)}
                    className={`py-1.5 rounded text-xs font-semibold transition-colors ${
                      active
                        ? "bg-accent text-white"
                        : "text-zinc-400 hover:text-zinc-100"
                    }`}
                  >
                    {f.label}
                  </button>
                );
              })}
            </div>
            <p className="text-[11px] text-zinc-400">
              {FORMATS.find((f) => f.id === format)?.desc}
            </p>
          </div>
        </div>

        <div className="px-5 py-3.5 bg-surface-1 border-t border-white/[0.06] flex items-center justify-end gap-2">
          <button
            type="button"
            disabled={busy !== null}
            onClick={() => runExport(true)}
            className="px-3.5 py-2 rounded-md bg-surface-2 hover:bg-surface-3 text-xs font-semibold text-zinc-200 hover:text-white flex items-center gap-1.5 disabled:opacity-50 transition-colors"
          >
            {busy === "copy" ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Copy className="w-3.5 h-3.5 text-zinc-400" />
            )}
            Copy Audio
          </button>
          <button
            type="button"
            disabled={busy !== null}
            onClick={() => runExport(false)}
            className="clippy-btn-primary px-4 py-2 rounded-md text-xs font-semibold flex items-center gap-1.5 disabled:opacity-50"
          >
            {busy === "save" ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Download className="w-3.5 h-3.5" />
            )}
            Save .{format.toUpperCase()}
          </button>
        </div>
      </div>
    </div>
  );
}
