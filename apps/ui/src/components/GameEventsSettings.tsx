import { useEffect, useMemo, useState } from "react";
import { Ban, Check, ExternalLink } from "lucide-react";
import type {
  AppConfig,
  ClipRecord,
  DaemonStatus,
  GameEventAction,
  GameEventSettings,
} from "../types";
import { api } from "../api";
import { ToggleSwitch } from "./ToggleSwitch";

export const FIVEM_RESOURCE_URL =
  "https://github.com/Gravxd/clippy/tree/main/plugins/fivem/clippy_fivem";
export const FIVEM_RESOURCE_DOWNLOAD_URL =
  "https://github.com/Gravxd/clippy/releases/latest/download/clippy_fivem.zip";

const BUILTIN_EVENTS: { id: string; label: string; hint: string }[] = [
  { id: "kill", label: "Kill", hint: "You eliminate another player" },
  { id: "death", label: "Death", hint: "You are killed or knocked down" },
];

const COOLDOWN_OPTIONS = [5, 10, 20, 30, 60] as const;

const ACTION_RESULT: Record<string, string> = {
  none: "Ignored",
  bookmark: "Bookmarked",
  clip: "Clipped",
};

function slugify(raw: string): string {
  let out = "";
  for (const ch of raw.toLowerCase()) {
    if (/[a-z0-9]/.test(ch)) {
      out += ch;
    } else if (out.length > 0 && !out.endsWith("-")) {
      out += "-";
    }
  }
  return out.replace(/-+$/, "").slice(0, 32);
}

/** Recent daemon servers arrive as `Name (endpoint)`. Split into display name and stable key. */
function parseRecentServer(display: string): { name: string; endpoint: string | null } {
  const m = display.match(/^(.*?)\s*\(([^()]+)\)$/);
  if (m) {
    const name = m[1].trim();
    const endpoint = m[2].trim();
    return { name: name || endpoint, endpoint };
  }
  return { name: display.trim(), endpoint: null };
}

/**
 * Extracts the server name from a FiveM event clip if present.
 * Event clips are formatted `... · {server_name}` (with `clip_type === "event"` or legacy `fivem` tags).
 */
function clipServerName(clip: ClipRecord): string | null {
  const parts = clip.title.split(" · ");
  if (parts.length < 2) return null;
  const candidate = parts[parts.length - 1].trim();
  if (!candidate) return null;
  if (clip.clip_type === "event") return candidate;
  const tags = clip.tags.map((t) => t.toLowerCase());
  if (!tags.includes("fivem")) return null;
  const slug = slugify(candidate);
  return slug && tags.includes(slug) ? candidate : null;
}

function timeAgo(iso: string): string {
  const secs = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 1000));
  if (secs < 60) return `${secs}s ago`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m ago`;
  return `${Math.floor(secs / 3600)}h ago`;
}

function Segmented<T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: { id: T; label: string }[];
  onChange: (next: T) => void;
}) {
  return (
    <div className="inline-flex p-0.5 rounded-md bg-surface-0 shrink-0">
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          aria-pressed={value === o.id}
          onClick={() => onChange(o.id)}
          className={`px-2.5 py-1 rounded text-xs font-semibold transition-colors ${
            value === o.id ? "bg-accent text-white" : "text-zinc-400 hover:text-zinc-100"
          }`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function ToggleRow({
  title,
  description,
  checked,
  onChange,
}: {
  title: string;
  description: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <div className="px-4 py-3.5 flex items-center justify-between gap-4">
      <div>
        <div className="text-xs font-semibold text-zinc-100">{title}</div>
        <div className="text-[11px] text-zinc-400 mt-0.5">{description}</div>
      </div>
      <ToggleSwitch checked={checked} onChange={onChange} ariaLabel={title} />
    </div>
  );
}

function SectionLabel({ children }: { children: string }) {
  return (
    <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 -mb-2.5">
      {children}
    </div>
  );
}

interface ServerEntry {
  /** Key stored in config.servers (endpoint when known, otherwise server name). */
  key: string;
  name: string;
  endpoint: string | null;
  clipCount: number;
  blocked: boolean;
}

interface GameEventsSettingsProps {
  draft: AppConfig;
  clips: ClipRecord[];
  daemon?: DaemonStatus;
  persist: (next: AppConfig) => void;
  highlightRing: (id: string) => string;
}

export function GameEventsSettings({
  draft,
  clips,
  daemon,
  persist,
  highlightRing,
}: GameEventsSettingsProps) {
  const ev = draft.game_events;
  const [delay, setDelay] = useState(ev.clip_delay_secs);
  const cooldownSecs = ev.clip_cooldown_secs ?? 20;

  useEffect(() => setDelay(ev.clip_delay_secs), [ev.clip_delay_secs]);

  const update = (patch: Partial<GameEventSettings>) =>
    persist({ ...draft, game_events: { ...ev, ...patch } });

  const setRule = (event: string, action: GameEventAction) => {
    const nextRules = { ...ev.rules, [event]: action };
    if (event === "death") nextRules.downed = action;
    if (event === "kill") nextRules.headshot = action;
    update({ rules: nextRules });
  };

  const blockedSet = useMemo(() => {
    if (ev.server_filter !== "block_list") return new Set<string>();
    const set = new Set<string>();
    for (const raw of ev.servers) {
      const trimmed = raw.trim();
      if (!trimmed) continue;
      set.add(trimmed.toLowerCase());
      const { name, endpoint } = parseRecentServer(trimmed);
      if (name) set.add(name.toLowerCase());
      if (endpoint) set.add(endpoint.toLowerCase());
    }
    return set;
  }, [ev.server_filter, ev.servers]);

  const serverEntries = useMemo<ServerEntry[]>(() => {
    const byName = new Map<string, ServerEntry>();
    const byKey = new Map<string, ServerEntry>();

    const isBlocked = (name: string, endpoint: string | null) =>
      blockedSet.has(name.toLowerCase()) ||
      (endpoint !== null && blockedSet.has(endpoint.toLowerCase()));

    // 1. Servers with at least one saved FiveM event clip.
    for (const clip of clips) {
      const name = clipServerName(clip);
      if (!name) continue;
      const lower = name.toLowerCase();
      const existing = byName.get(lower);
      if (existing) {
        existing.clipCount += 1;
      } else {
        const entry: ServerEntry = {
          key: name,
          name,
          endpoint: null,
          clipCount: 1,
          blocked: isBlocked(name, null),
        };
        byName.set(lower, entry);
        byKey.set(lower, entry);
      }
    }

    // 2. Enrich with endpoint from daemon's recent servers (or add if seen this session).
    for (const raw of daemon?.recent_game_servers ?? []) {
      const { name, endpoint } = parseRecentServer(raw);
      if (!name) continue;
      const lowerName = name.toLowerCase();
      const lowerEnd = endpoint?.toLowerCase() ?? null;
      const existing = byName.get(lowerName) ?? (lowerEnd ? byKey.get(lowerEnd) : undefined);
      if (existing) {
        if (endpoint && !existing.endpoint) {
          existing.endpoint = endpoint;
          existing.key = endpoint;
          byKey.set(endpoint.toLowerCase(), existing);
        }
        existing.blocked = isBlocked(existing.name, existing.endpoint);
      } else {
        const key = endpoint ?? name;
        const entry: ServerEntry = {
          key,
          name,
          endpoint,
          clipCount: 0,
          blocked: isBlocked(name, endpoint),
        };
        byName.set(lowerName, entry);
        byKey.set(key.toLowerCase(), entry);
      }
    }

    // 3. Include any already-blocked servers so the user can always unblock them.
    if (ev.server_filter === "block_list") {
      for (const raw of ev.servers) {
        const trimmed = raw.trim();
        if (!trimmed) continue;
        const { name, endpoint } = parseRecentServer(trimmed);
        const lowerName = name.toLowerCase();
        const lowerEnd = endpoint?.toLowerCase() ?? null;
        const existing =
          byName.get(lowerName) ??
          (lowerEnd ? byKey.get(lowerEnd) : undefined) ??
          byKey.get(trimmed.toLowerCase());
        if (existing) {
          if (endpoint && !existing.endpoint) {
            existing.endpoint = endpoint;
            byKey.set(endpoint.toLowerCase(), existing);
          }
          existing.blocked = true;
          continue;
        }
        const key = endpoint ?? name;
        const entry: ServerEntry = {
          key,
          name,
          endpoint,
          clipCount: 0,
          blocked: true,
        };
        byKey.set(key.toLowerCase(), entry);
        byName.set(lowerName, entry);
      }
    }

    return Array.from(new Set(byName.values())).sort((a, b) => {
      if (a.blocked !== b.blocked) return a.blocked ? -1 : 1;
      if (a.clipCount !== b.clipCount) return b.clipCount - a.clipCount;
      return a.name.localeCompare(b.name);
    });
  }, [clips, daemon?.recent_game_servers, ev.server_filter, ev.servers, blockedSet]);

  const toggleBlockServer = (entry: ServerEntry) => {
    const currentBlocked = ev.server_filter === "block_list" ? ev.servers : [];
    const matchTargets = new Set(
      [entry.key, entry.name, entry.endpoint]
        .filter((s): s is string => Boolean(s && s.trim()))
        .map((s) => s.trim().toLowerCase())
    );
    const matchesEntry = (raw: string) => {
      const t = raw.trim();
      if (!t) return false;
      if (matchTargets.has(t.toLowerCase())) return true;
      const parsed = parseRecentServer(t);
      return (
        matchTargets.has(parsed.name.toLowerCase()) ||
        (parsed.endpoint !== null && matchTargets.has(parsed.endpoint.toLowerCase()))
      );
    };
    const filtered = currentBlocked.filter((s) => !matchesEntry(s));
    const stored =
      entry.endpoint && entry.endpoint.toLowerCase() !== entry.name.toLowerCase()
        ? `${entry.name} (${entry.endpoint})`
        : entry.name;
    const nextServers = entry.blocked ? filtered : [...filtered, stored];
    update({
      server_filter: nextServers.length > 0 ? "block_list" : "allow_all",
      servers: nextServers,
    });
  };

  const commitDelay = (value: number) => {
    if (value !== ev.clip_delay_secs) update({ clip_delay_secs: value });
  };

  const last = daemon?.last_game_event ?? null;

  return (
    <>
      <SectionLabel>Game Events</SectionLabel>
      <div
        data-setting-id="games-events-enabled"
        className={`rounded-lg bg-surface-2 divide-y divide-white/[0.06] ${highlightRing("games-events-enabled")}`}
      >
        <div className="px-4 py-3.5 flex items-center justify-between gap-4">
          <div>
            <div className="flex items-center gap-2">
              <span className="text-xs font-semibold text-zinc-100">
                Allow FiveM servers to send game events
              </span>
              <span className="px-1.5 py-0.2 rounded bg-amber-500/15 text-[9px] font-bold uppercase tracking-wide text-amber-300">
                Beta
              </span>
              <span className="px-1.5 py-0.2 rounded bg-white/[0.06] text-[9px] font-semibold uppercase tracking-wide text-zinc-300">
                FiveM only
              </span>
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Only servers running Clippy&apos;s FiveM resource can automatically clip or bookmark moments like kills and deaths. They cannot control anything else.
            </div>
          </div>
          <ToggleSwitch
            checked={ev.enabled}
            onChange={(v) => update({ enabled: v })}
            ariaLabel="Allow FiveM servers to send game events"
          />
        </div>
        <div className="px-4 py-3 flex items-center justify-between gap-4 text-[11px]">
          {last ? (
            <span className="text-zinc-400 min-w-0 truncate">
              Last event:{" "}
              <span className="text-zinc-200 font-semibold">{last.label}</span>
              {last.server ? ` · ${last.server}` : ""} · {timeAgo(last.at)}
              <span className="text-zinc-500"> → </span>
              <span className="text-zinc-200">{ACTION_RESULT[last.action] ?? last.action}</span>
            </span>
          ) : (
            <span className="text-zinc-400">
              Currently limited to FiveM servers running Clippy&apos;s official resource. Server owners can grab it on GitHub.
            </span>
          )}
          <button
            type="button"
            onClick={() => api.openExternalUrl(FIVEM_RESOURCE_URL)}
            className="text-xs font-semibold text-zinc-300 hover:text-white flex items-center gap-1.5 shrink-0"
          >
            <ExternalLink className="w-3.5 h-3.5 text-zinc-400" />
            GitHub
          </button>
        </div>
      </div>

      <SectionLabel>Events</SectionLabel>
      <div
        data-setting-id="games-events-rules"
        className={`rounded-lg bg-surface-2 divide-y divide-white/[0.06] ${highlightRing("games-events-rules")}`}
      >
        <div className="px-4 py-3 text-[11px] text-zinc-400 leading-relaxed space-y-1">
          {draft.capture.full_session_recording ? (
            <div>
              Full Session Recording is on — enabled events automatically drop timeline bookmarks in your recording.
            </div>
          ) : (
            <div>
              Instant Replay mode — enabled events automatically save a clip. Turn on Full Session Recording to drop bookmarks instead.
            </div>
          )}
          {draft.capture.capture_mode === "primary_monitor" && (
            <div className="flex items-center justify-between gap-3 pt-1 text-zinc-500">
              <span>
                Capture Source is set to Full Screen — event clips skip if FiveM is minimized or covered on your main monitor so your desktop isn&apos;t clipped.
              </span>
              <button
                type="button"
                onClick={() =>
                  persist({
                    ...draft,
                    capture: { ...draft.capture, capture_mode: "active_game" },
                  })
                }
                className="px-2.5 py-1 rounded-md bg-surface-0 hover:bg-surface-3 border border-white/[0.08] text-[11px] font-semibold text-zinc-200 hover:text-white shrink-0 transition-colors"
              >
                Use Game Window
              </button>
            </div>
          )}
        </div>
        {BUILTIN_EVENTS.map((b) => {
          const isOn = (ev.rules[b.id] ?? ev.custom_default) !== "off";
          return (
            <ToggleRow
              key={b.id}
              title={b.label}
              description={b.hint}
              checked={isOn}
              onChange={(on) => setRule(b.id, on ? "clip" : "off")}
            />
          );
        })}
      </div>

      <SectionLabel>Clip Behavior</SectionLabel>
      <div
        data-setting-id="games-events-clips"
        className={`rounded-lg bg-surface-2 divide-y divide-white/[0.06] ${highlightRing("games-events-clips")}`}
      >
        <div className="px-4 py-3.5 space-y-2.5">
          <div className="flex items-center justify-between gap-4 text-xs">
            <div>
              <div className="font-semibold text-zinc-100">Keep recording after the event</div>
              <div className="text-[11px] text-zinc-400 mt-0.5">
                Waits before saving so the aftermath is in the clip. Events close together share one clip.
              </div>
            </div>
            <span className="font-mono font-semibold text-zinc-200 tabular-nums shrink-0">
              {delay}s
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={15}
            step={1}
            value={delay}
            onChange={(e) => setDelay(Number(e.target.value))}
            onPointerUp={(e) => commitDelay(Number(e.currentTarget.value))}
            onKeyUp={(e) => commitDelay(Number(e.currentTarget.value))}
            className="w-full clippy-slider"
          />
        </div>
        <div className="px-4 py-3.5 flex items-center justify-between gap-4">
          <div>
            <div className="text-xs font-semibold text-zinc-100">Cooldown between clips</div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Minimum gap before another event can start a new clip. Events inside the cooldown are bookmarked instead.
            </div>
          </div>
          <Segmented
            value={String(cooldownSecs)}
            options={COOLDOWN_OPTIONS.map((n) => ({ id: String(n), label: `${n}s` }))}
            onChange={(n) => update({ clip_cooldown_secs: Number(n) })}
          />
        </div>
        <ToggleRow
          title="Name clips after the event"
          description={'For example "Kill · Pistol · Example RP".'}
          checked={ev.rename_clips}
          onChange={(v) => update({ rename_clips: v })}
        />
        <ToggleRow
          title="Play sound on event clips"
          description="Play the clip-saved chime when a game event automatically saves a clip."
          checked={ev.play_sound ?? true}
          onChange={(v) => update({ play_sound: v })}
        />
        <ToggleRow
          title="Notify on bookmarks"
          description="Show the in-game popup for bookmarks too, not just saved clips."
          checked={ev.toast_on_bookmark}
          onChange={(v) => update({ toast_on_bookmark: v })}
        />
      </div>

      <SectionLabel>Privacy</SectionLabel>
      <div
        data-setting-id="games-events-privacy"
        className={`rounded-lg bg-surface-2 divide-y divide-white/[0.06] ${highlightRing("games-events-privacy")}`}
      >
        <ToggleRow
          title="Save event details in bookmark notes"
          description="Weapon, player IDs (never names), and location. Off keeps just the event name."
          checked={ev.store_context_notes}
          onChange={(v) => update({ store_context_notes: v })}
        />
      </div>

      <SectionLabel>Blocked Servers</SectionLabel>
      <div
        data-setting-id="games-events-servers"
        className={`rounded-lg bg-surface-2 divide-y divide-white/[0.06] ${highlightRing("games-events-servers")}`}
      >
        <div className="px-4 py-3">
          <div className="text-xs font-semibold text-zinc-100">Servers you&apos;ve clipped on</div>
          <div className="text-[11px] text-zinc-400 mt-0.5">
            All servers are allowed by default. Block any server here to ignore its events.
          </div>
        </div>

        {serverEntries.length === 0 ? (
          <div className="px-4 py-3.5 text-[11px] text-zinc-500">
            No servers yet. Once a server saves a clip or sends an event, it will appear here so you can block it in one click.
          </div>
        ) : (
          serverEntries.map((entry) => (
            <div
              key={entry.key}
              className="px-4 py-3 flex items-center justify-between gap-4"
            >
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <span
                    className={`text-xs font-semibold truncate ${
                      entry.blocked ? "text-zinc-500 line-through" : "text-zinc-100"
                    }`}
                  >
                    {entry.name}
                  </span>
                  {entry.blocked && (
                    <span className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-rose-500/15 text-rose-300 shrink-0">
                      Blocked
                    </span>
                  )}
                </div>
                <div className="text-[11px] text-zinc-400 mt-0.5 flex items-center gap-2 truncate">
                  {entry.clipCount > 0 && (
                    <span>
                      {entry.clipCount} {entry.clipCount === 1 ? "clip" : "clips"}
                    </span>
                  )}
                  {entry.endpoint && entry.endpoint !== entry.name && (
                    <span className="font-mono text-zinc-500 truncate">{entry.endpoint}</span>
                  )}
                  {entry.clipCount === 0 && !entry.endpoint && (
                    <span className="text-zinc-500">
                      {entry.blocked ? "Blocked server" : "Seen this session"}
                    </span>
                  )}
                </div>
              </div>
              <button
                type="button"
                onClick={() => toggleBlockServer(entry)}
                className={`px-2.5 py-1.5 rounded-md text-xs font-semibold inline-flex items-center gap-1.5 shrink-0 transition-colors ${
                  entry.blocked
                    ? "bg-surface-0 hover:bg-surface-3 text-zinc-200 border border-white/[0.08]"
                    : "bg-surface-0 hover:bg-rose-500/15 text-zinc-300 hover:text-rose-300 border border-white/[0.08]"
                }`}
              >
                {entry.blocked ? (
                  <>
                    <Check className="w-3.5 h-3.5 text-emerald-400" /> Unblock
                  </>
                ) : (
                  <>
                    <Ban className="w-3.5 h-3.5" /> Block
                  </>
                )}
              </button>
            </div>
          ))
        )}
      </div>
    </>
  );
}
