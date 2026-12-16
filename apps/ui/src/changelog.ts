export type ChangeKind = "added" | "improved" | "fixed";

export interface ChangeEntry {
  kind: ChangeKind;
  text: string;
}

export interface ReleaseNotes {
  version: string;
  date: string;
  headline: string;
  changes: ChangeEntry[];
}

export const CHANGELOG: ReleaseNotes[] = [
  {
    version: "0.1.5",
    date: "Latest",
    headline: "Multi-Track Editor Mode, 4K Capture & Smarter Audio",
    changes: [
      {
        kind: "added",
        text: "New Plugins tab with 1-click Elgato Stream Deck plugin — includes Take Clip and Record Toggle (with live recording timer on the key).",
      },
      {
        kind: "added",
        text: "Premiere-style Editor Mode — expand any clip into stacked Video + individual Audio tracks with per-track waveforms, live playback meters, middle-section split & cut, and clickable timeline bookmarks.",
      },
      {
        kind: "added",
        text: "4K (2160p) capture preset & monitor-aware resolution detection across Setup Wizard, Settings, and Per-Game Overrides.",
      },
      {
        kind: "added",
        text: "Live audio level meters in Settings → Audio, Mic Noise Gate with adjustable threshold, and optional Push-to-Talk.",
      },
      {
        kind: "added",
        text: "Library sorting (Newest, Oldest, Largest, Longest), custom Clip Tags, and Multi-Select mode for bulk delete, bulk favorite, and stitching.",
      },
      {
        kind: "added",
        text: "Custom storage limit (GB), Space Used by Game breakdown bar, and Manual Cleanup by game and timeframe.",
      },
      {
        kind: "added",
        text: "Native Save As browse dialog when exporting clips (defaulting to your clips storage folder) plus Smooth Audio Fade In / Out.",
      },
      {
        kind: "added",
        text: "Overlay corner position picker, Save Sound volume slider, optional Long Recording REC corner pill, and Ignored Apps list.",
      },
      {
        kind: "improved",
        text: "Unclogged multi-device audio lists (like Elgato Wave Link): active devices stay pinned at the top, extra inactive channels collapse cleanly, silent clip tracks can be hidden, and a 1-click Discord / Voice toggle sits right in the mixer.",
      },
      {
        kind: "improved",
        text: "Setup Wizard now auto-selects your default Windows output & microphone, Bookmark keybind starts unset, and the Windows installer has refreshed Clippy artwork.",
      },
    ],
  },
  {
    version: "0.1.4",
    date: "Previous",
    headline: "Game Icons, Smooth Updates & UI Polish",
    changes: [
      {
        kind: "added",
        text: "Real game icons extracted locally for Library filter pills, clip cards, and the top bar.",
      },
      {
        kind: "added",
        text: "Separate System & Accessibility tabs, rotating AppData diagnostic logs, and smooth 80%–125% Interface Scale slider.",
      },
      {
        kind: "improved",
        text: "Interactive Check for Updates states, instant optimistic Pause/Resume feedback, and longer in-game clip toast visibility.",
      },
      {
        kind: "fixed",
        text: "Fixed hardware encoder session leak when changing settings repeatedly and prevented settings changes from interrupting active capture unnecessarily.",
      },
    ],
  },
];

export function compareVersions(a: string, b: string): number {
  const pa = a.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  const pb = b.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (diff !== 0) return diff;
  }
  return 0;
}
