//! `POST /events/game`: bookmarks and clips requested by in-game integrations such as the
//! `clippy_fivem` resource. Requests come from untrusted web content (CEF/NUI pages), so they
//! can only ever bookmark or clip, within the player's rules and the limits below.

use crate::buffer::ClipExtras;
use chrono::Local;
use clippy_core::config::{GameEventAction, GameEventSettings};
use clippy_core::db::normalize_tags;
use clippy_core::ipc::{DaemonStatus, GameEventSummary};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

pub const MAX_BODY_BYTES: usize = 4096;
pub const MAX_CLIP_DELAY_SECS: u32 = 15;

const BUCKET_BURST: f64 = 5.0;
const BUCKET_REFILL_PER_SEC: f64 = 12.0 / 60.0;
const EVENT_COOLDOWN: Duration = Duration::from_secs(2);
const CLIP_FLOOR: Duration = Duration::from_secs(20);
const CLIP_HARD_WINDOW: Duration = Duration::from_secs(MAX_CLIP_DELAY_SECS as u64);
const HOUR: Duration = Duration::from_secs(3600);
const MAX_AGO_MS: f64 = 10_000.0;
const MAX_TITLE_TAGS: usize = 8;

pub fn is_cfx_nui_origin(origin: &str) -> bool {
    origin.strip_prefix("https://cfx-nui-").is_some_and(|name| {
        (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

fn is_valid_event_name(name: &str) -> bool {
    (1..=48).contains(&name.len())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b':' | b'-')
        })
}

/// Drops control characters and FiveM `^0`-`^9` colour codes, collapses whitespace and caps
/// the result at `max` characters.
pub fn clean_text(raw: &str, max: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max * 4));
    let mut chars = raw.chars().peekable();
    let mut pending_space = false;
    while let Some(c) = chars.next() {
        if c == '^' && chars.peek().is_some_and(|n| n.is_ascii_digit()) {
            chars.next();
            continue;
        }
        if c.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if c.is_control() {
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(c);
    }
    out.chars()
        .take(max)
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn clean_tag(raw: &str) -> String {
    let lowered = clean_text(raw, 24).to_lowercase();
    lowered
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        .collect::<String>()
        .trim()
        .to_string()
}

fn slug(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(32).collect()
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawServer {
    name: String,
    endpoint: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawEvent {
    event: String,
    kind: String,
    label: String,
    ago_ms: f64,
    note: String,
    tags: Value,
    server: RawServer,
    context: Value,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventContext {
    pub weapon: String,
    pub other_name: String,
    pub other_id: Option<u32>,
    pub zone: String,
}

impl EventContext {
    fn from_map(map: &Map<String, Value>) -> Self {
        let text = |key: &str, max: usize| {
            map.get(key)
                .and_then(Value::as_str)
                .map(|s| clean_text(s, max))
                .unwrap_or_default()
        };
        Self {
            weapon: text("weapon", 32),
            other_name: text("other_name", 32),
            other_id: map
                .get("other_id")
                .and_then(Value::as_u64)
                .filter(|id| *id <= u16::MAX as u64)
                .map(|id| id as u32),
            zone: text("zone", 48),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameEvent {
    pub event: String,
    pub kind: &'static str,
    pub label: String,
    pub ago_ms: u32,
    pub note: String,
    pub tags: Vec<String>,
    pub server_name: String,
    pub server_endpoint: String,
    pub context: EventContext,
}

impl GameEvent {
    pub fn server_display(&self) -> Option<String> {
        match (self.server_name.is_empty(), self.server_endpoint.is_empty()) {
            (false, false) => Some(format!("{} ({})", self.server_name, self.server_endpoint)),
            (false, true) => Some(self.server_name.clone()),
            (true, false) => Some(self.server_endpoint.clone()),
            (true, true) => None,
        }
    }
}

/// Parses and sanitizes a request body. Unknown fields are ignored so older clients keep working.
pub fn parse_event(body: &[u8]) -> Option<GameEvent> {
    let raw: RawEvent = serde_json::from_slice(body).ok()?;
    let event = raw.event.trim().to_string();
    if !is_valid_event_name(&event) {
        return None;
    }
    let kind = match raw.kind.as_str() {
        "highlight" => "highlight",
        "kill" => "kill",
        "death" => "death",
        _ => "event",
    };
    let mut label = clean_text(&raw.label, 48);
    if label.is_empty() {
        label = event.clone();
    }
    let ago_ms = if raw.ago_ms.is_finite() {
        raw.ago_ms.clamp(0.0, MAX_AGO_MS) as u32
    } else {
        0
    };
    let tags = raw
        .tags
        .as_array()
        .into_iter()
        .flatten()
        .take(3)
        .filter_map(Value::as_str)
        .map(clean_tag)
        .filter(|t| !t.is_empty())
        .collect();

    Some(GameEvent {
        event,
        kind,
        label,
        ago_ms,
        note: clean_text(&raw.note, 120),
        tags,
        server_name: clean_text(&raw.server.name, 64),
        server_endpoint: clean_text(&raw.server.endpoint, 64),
        context: raw
            .context
            .as_object()
            .map(EventContext::from_map)
            .unwrap_or_default(),
    })
}

/// Bookmark note such as `Headshot · Pistol · vs John (#12) · Mission Row`.
pub fn bookmark_note(ev: &GameEvent, settings: &GameEventSettings) -> String {
    if !settings.store_context_notes {
        return ev.label.clone();
    }
    let ctx = &ev.context;
    let mut parts = vec![ev.label.clone()];
    if !ctx.weapon.is_empty() {
        parts.push(ctx.weapon.clone());
    }
    if settings.store_player_names {
        let other = match (ctx.other_name.is_empty(), ctx.other_id) {
            (false, Some(id)) => Some(format!("vs {} (#{id})", ctx.other_name)),
            (false, None) => Some(format!("vs {}", ctx.other_name)),
            (true, Some(id)) => Some(format!("vs #{id}")),
            (true, None) => None,
        };
        parts.extend(other);
    }
    if !ctx.zone.is_empty() {
        parts.push(ctx.zone.clone());
    }
    if !ev.note.is_empty() {
        parts.push(ev.note.clone());
    }
    parts.join(" · ")
}

/// Rate limits for one IPC thread. Clip windows mirror [`PendingEventClip`] so a burst of
/// clip-worthy events becomes a single clip, and further clips are held to a 20 s floor and
/// an hourly cap (excess clips are downgraded to bookmarks, never dropped).
pub struct EventLimiter {
    tokens: f64,
    refilled_at: Instant,
    last_by_event: HashMap<String, Instant>,
    clip_starts: VecDeque<Instant>,
    open_clip: Option<(Instant, Instant)>,
}

impl EventLimiter {
    pub fn new(now: Instant) -> Self {
        Self {
            tokens: BUCKET_BURST,
            refilled_at: now,
            last_by_event: HashMap::new(),
            clip_starts: VecDeque::new(),
            open_clip: None,
        }
    }

    /// Global token bucket plus a per-event-name cooldown.
    pub fn admit(&mut self, event: &str, now: Instant) -> bool {
        let elapsed = now
            .saturating_duration_since(self.refilled_at)
            .as_secs_f64();
        self.tokens = (self.tokens + elapsed * BUCKET_REFILL_PER_SEC).min(BUCKET_BURST);
        self.refilled_at = now;

        if self
            .last_by_event
            .get(event)
            .is_some_and(|t| now.saturating_duration_since(*t) < EVENT_COOLDOWN)
        {
            return false;
        }
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        if self.last_by_event.len() >= 256 {
            self.last_by_event
                .retain(|_, t| now.saturating_duration_since(*t) < EVENT_COOLDOWN);
        }
        self.last_by_event.insert(event.to_string(), now);
        true
    }

    /// Returns `Some(true)` for a new clip, `Some(false)` to join the clip still waiting for
    /// its post-roll, or `None` when the clip must be downgraded to a bookmark.
    pub fn clip(&mut self, now: Instant, delay: Duration, max_per_hour: u32) -> Option<bool> {
        if let Some((deadline, hard)) = self.open_clip {
            if now < deadline {
                self.open_clip = Some(((now + delay).min(hard), hard));
                return Some(false);
            }
        }
        while self
            .clip_starts
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= HOUR)
        {
            self.clip_starts.pop_front();
        }
        let floor_ok = self
            .clip_starts
            .back()
            .map_or(true, |t| now.saturating_duration_since(*t) >= CLIP_FLOOR);
        if !floor_ok || self.clip_starts.len() >= max_per_hour as usize {
            return None;
        }
        self.clip_starts.push_back(now);
        let hard = now + CLIP_HARD_WINDOW;
        self.open_clip = Some(((now + delay).min(hard), hard));
        Some(true)
    }
}

pub fn clip_delay(settings: &GameEventSettings) -> Duration {
    Duration::from_secs(settings.clip_delay_secs.min(MAX_CLIP_DELAY_SECS) as u64)
}

pub fn action_label(action: GameEventAction) -> &'static str {
    match action {
        GameEventAction::Off => "none",
        GameEventAction::Bookmark => "bookmark",
        GameEventAction::Clip => "clip",
    }
}

/// Handed from the IPC thread to the main loop once every gate has passed.
#[derive(Debug, Clone)]
pub struct AcceptedGameEvent {
    pub event: GameEvent,
    pub note: String,
    pub action: GameEventAction,
    pub new_clip: bool,
    pub received_at: Instant,
}

/// A clip waiting for its post-roll. Later clip events extend the deadline up to a hard cap.
pub struct PendingEventClip {
    pub deadline: Instant,
    hard_deadline: Instant,
    pub events: Vec<GameEvent>,
}

impl PendingEventClip {
    pub fn new(ev: GameEvent, now: Instant, delay: Duration) -> Self {
        let hard_deadline = now + CLIP_HARD_WINDOW;
        Self {
            deadline: (now + delay).min(hard_deadline),
            hard_deadline,
            events: vec![ev],
        }
    }

    pub fn join(&mut self, ev: GameEvent, now: Instant, delay: Duration) {
        self.deadline = (now + delay).min(self.hard_deadline);
        self.events.push(ev);
    }
}

fn clip_title(events: &[GameEvent]) -> Option<String> {
    let first = events.first()?;
    let mut parts = Vec::new();
    if events.len() == 1 {
        parts.push(first.label.clone());
        if !first.context.weapon.is_empty() {
            parts.push(first.context.weapon.clone());
        }
    } else {
        let mut labels: Vec<&str> = Vec::new();
        for e in events {
            if !labels.contains(&e.label.as_str()) {
                labels.push(&e.label);
            }
        }
        parts.push(match labels.as_slice() {
            [only] => format!("{}× {only}", events.len()),
            few if few.len() <= 3 => few.join(" + "),
            _ => format!("{} events", events.len()),
        });
    }
    if let Some(server) = events
        .iter()
        .map(|e| &e.server_name)
        .find(|s| !s.is_empty())
    {
        parts.push(server.clone());
    }
    Some(parts.join(" · "))
}

fn clip_tags(events: &[GameEvent]) -> Vec<String> {
    let mut tags = vec!["fivem".to_string()];
    tags.extend(events.iter().map(|e| e.event.clone()));
    tags.extend(
        events
            .iter()
            .map(|e| slug(&e.server_name))
            .filter(|s| !s.is_empty()),
    );
    tags.extend(events.iter().flat_map(|e| e.tags.iter().cloned()));
    let mut tags = normalize_tags(&tags);
    tags.truncate(MAX_TITLE_TAGS);
    tags
}

pub fn clip_extras(events: &[GameEvent], settings: &GameEventSettings) -> ClipExtras {
    ClipExtras {
        title_override: settings.rename_clips.then(|| clip_title(events)).flatten(),
        tags: if settings.add_tags {
            clip_tags(events)
        } else {
            Vec::new()
        },
    }
}

fn push_recent(list: &mut Vec<String>, value: String, cap: usize) {
    list.retain(|v| !v.eq_ignore_ascii_case(&value));
    list.insert(0, value);
    list.truncate(cap);
}

pub fn record_status(status: &mut DaemonStatus, ev: &GameEvent, action: GameEventAction) {
    let server = ev.server_display();
    status.last_game_event = Some(GameEventSummary {
        event: ev.event.clone(),
        label: ev.label.clone(),
        server: server.clone(),
        action: action_label(action).to_string(),
        at: Local::now().to_rfc3339(),
    });
    push_recent(&mut status.recent_game_events, ev.event.clone(), 20);
    if let Some(s) = server {
        push_recent(&mut status.recent_game_servers, s, 10);
    }
}

pub fn status_shows_fivem(status: &DaemonStatus) -> bool {
    status
        .active_game
        .as_deref()
        .is_some_and(|g| g.eq_ignore_ascii_case("FiveM"))
        || status
            .active_process
            .as_deref()
            .is_some_and(|p| p.to_ascii_lowercase().starts_with("fivem_"))
}

pub fn is_fivem_game_process(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("fivem_") && n.ends_with("gtaprocess.exe")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clippy_core::config::ServerFilterMode;

    fn event(name: &str) -> GameEvent {
        parse_event(format!(r#"{{"event":"{name}","label":"Kill"}}"#).as_bytes()).unwrap()
    }

    #[test]
    fn origin_accepts_only_cfx_nui_https() {
        assert!(is_cfx_nui_origin("https://cfx-nui-clippy_fivem"));
        assert!(is_cfx_nui_origin("https://cfx-nui-my-resource"));
        assert!(!is_cfx_nui_origin("http://cfx-nui-x"));
        assert!(!is_cfx_nui_origin("https://cfx-nui-x.evil.com"));
        assert!(!is_cfx_nui_origin("https://cfx-nui-"));
        assert!(!is_cfx_nui_origin("https://cfx-nui-x/"));
        assert!(!is_cfx_nui_origin("https://cfx-nui-x:443"));
        assert!(!is_cfx_nui_origin(&format!(
            "https://cfx-nui-{}",
            "a".repeat(65)
        )));
        assert!(!is_cfx_nui_origin("null"));
        assert!(!is_cfx_nui_origin(""));
    }

    #[test]
    fn sanitize_strips_codes_controls_and_caps_lengths() {
        assert_eq!(
            clean_text("  ^1Example ^7RP\u{0}\n\tCity ", 64),
            "Example RP City"
        );
        assert_eq!(clean_text("^^12", 8), "^2");
        assert_eq!(clean_text(&"x".repeat(500), 48).len(), 48);

        let body = format!(
            r#"{{"v":1,"event":"heist:complete","kind":"bogus","label":"^2Pacific\u0007 Heist",
            "ago_ms":99999,"note":"{}","tags":["Big Score!","^1loud","a","b"],
            "server":{{"name":"^5Example RP","endpoint":"1.2.3.4:30120"}},
            "context":{{"weapon":"Pistol","other_id":12,"distance":23.44,"secret":"x","zone":7}},
            "unknown":true}}"#,
            "n".repeat(300)
        );
        let ev = parse_event(body.as_bytes()).unwrap();
        assert_eq!(ev.event, "heist:complete");
        assert_eq!(ev.kind, "event");
        assert_eq!(ev.label, "Pacific Heist");
        assert_eq!(ev.ago_ms, 10_000);
        assert_eq!(ev.note.chars().count(), 120);
        assert_eq!(ev.tags, ["big score", "loud", "a"]);
        assert_eq!(ev.server_name, "Example RP");
        assert_eq!(ev.context.weapon, "Pistol");
        assert_eq!(ev.context.other_id, Some(12));
        assert!(ev.context.zone.is_empty());
    }

    #[test]
    fn rejects_bad_names_and_bodies() {
        assert!(parse_event(br#"{"event":"Kill"}"#).is_none());
        assert!(parse_event(br#"{"event":"a b"}"#).is_none());
        assert!(parse_event(br#"{"event":""}"#).is_none());
        assert!(parse_event(format!(r#"{{"event":"{}"}}"#, "a".repeat(49)).as_bytes()).is_none());
        assert!(parse_event(b"not json").is_none());
        assert!(parse_event(br#"{"event":"kill","kind":7}"#).is_none());
        let lua_empty = parse_event(br#"{"event":"kill","tags":{},"context":[]}"#).unwrap();
        assert!(lua_empty.tags.is_empty());
        let ev = parse_event(br#"{"event":"kill"}"#).unwrap();
        assert_eq!(ev.label, "kill");
    }

    #[test]
    fn token_bucket_and_cooldown_limit_bursts() {
        let t0 = Instant::now();
        let mut lim = EventLimiter::new(t0);
        assert!(lim.admit("kill", t0));
        assert!(!lim.admit("kill", t0 + Duration::from_millis(500)));
        for (i, name) in ["a", "b", "c", "d"].iter().enumerate() {
            assert!(lim.admit(name, t0 + Duration::from_millis(i as u64)));
        }
        assert!(!lim.admit("e", t0 + Duration::from_millis(10)));
        assert!(lim.admit("e", t0 + Duration::from_secs(5)));
        assert!(!lim.admit("f", t0 + Duration::from_secs(5)));
    }

    #[test]
    fn clips_coalesce_then_respect_floor_and_hourly_cap() {
        let t0 = Instant::now();
        let delay = Duration::from_secs(4);
        let mut lim = EventLimiter::new(t0);
        assert_eq!(lim.clip(t0, delay, 2), Some(true));
        assert_eq!(lim.clip(t0 + Duration::from_secs(3), delay, 2), Some(false));
        assert_eq!(lim.clip(t0 + Duration::from_secs(12), delay, 2), None);
        assert_eq!(lim.clip(t0 + Duration::from_secs(20), delay, 2), Some(true));
        assert_eq!(lim.clip(t0 + Duration::from_secs(60), delay, 2), None);
        assert_eq!(
            lim.clip(t0 + HOUR + Duration::from_secs(1), delay, 2),
            Some(true)
        );
    }

    #[test]
    fn coalescing_never_passes_hard_deadline() {
        let t0 = Instant::now();
        let delay = Duration::from_secs(4);
        let mut pending = PendingEventClip::new(event("kill"), t0, delay);
        for s in [3, 6, 9, 12, 14] {
            pending.join(event("kill"), t0 + Duration::from_secs(s), delay);
        }
        assert_eq!(pending.deadline, t0 + CLIP_HARD_WINDOW);
        assert_eq!(pending.events.len(), 6);
    }

    #[test]
    fn rule_resolution_uses_builtin_custom_and_default() {
        let mut settings = GameEventSettings::default();
        assert_eq!(settings.action_for("headshot"), GameEventAction::Clip);
        assert_eq!(settings.action_for("downed"), GameEventAction::Off);
        assert_eq!(
            settings.action_for("heist:complete"),
            GameEventAction::Bookmark
        );
        settings
            .rules
            .insert("heist:complete".into(), GameEventAction::Clip);
        settings.custom_default = GameEventAction::Off;
        assert_eq!(settings.action_for("heist:complete"), GameEventAction::Clip);
        assert_eq!(settings.action_for("race:win"), GameEventAction::Off);
        settings.server_filter = ServerFilterMode::AllowList;
        assert!(!settings.server_allowed("Example RP", "1.2.3.4:30120"));
    }

    #[test]
    fn notes_titles_and_tags_follow_settings() {
        let ev = parse_event(
            br#"{"event":"headshot","label":"Headshot","tags":["pvp"],
            "server":{"name":"Example RP"},
            "context":{"weapon":"Pistol","other_name":"John","other_id":12,"zone":"Mission Row"}}"#,
        )
        .unwrap();
        let mut settings = GameEventSettings::default();
        assert_eq!(
            bookmark_note(&ev, &settings),
            "Headshot · Pistol · vs John (#12) · Mission Row"
        );
        settings.store_player_names = false;
        assert_eq!(
            bookmark_note(&ev, &settings),
            "Headshot · Pistol · Mission Row"
        );
        settings.store_context_notes = false;
        assert_eq!(bookmark_note(&ev, &settings), "Headshot");

        let extras = clip_extras(std::slice::from_ref(&ev), &settings);
        assert_eq!(
            extras.title_override.as_deref(),
            Some("Headshot · Pistol · Example RP")
        );
        assert_eq!(extras.tags, ["fivem", "headshot", "example-rp", "pvp"]);

        let kill = event("kill");
        let triple = clip_extras(&[kill.clone(), kill.clone(), kill], &settings);
        assert_eq!(triple.title_override.as_deref(), Some("3× Kill"));

        settings.rename_clips = false;
        settings.add_tags = false;
        let plain = clip_extras(&[ev], &settings);
        assert!(plain.title_override.is_none());
        assert!(plain.tags.is_empty());
    }

    #[test]
    fn status_tracks_recent_events_and_servers() {
        let mut status = DaemonStatus::default();
        let ev = parse_event(br#"{"event":"kill","server":{"name":"RP","endpoint":"1.2.3.4:1"}}"#)
            .unwrap();
        record_status(&mut status, &ev, GameEventAction::Clip);
        record_status(&mut status, &event("death"), GameEventAction::Bookmark);
        record_status(&mut status, &ev, GameEventAction::Bookmark);
        assert_eq!(status.recent_game_events, ["kill", "death"]);
        assert_eq!(status.recent_game_servers, ["RP (1.2.3.4:1)"]);
        assert_eq!(status.last_game_event.unwrap().action, "bookmark");
        assert!(is_fivem_game_process("FiveM_b3095_GTAProcess.exe"));
        assert!(!is_fivem_game_process("FiveM.exe"));
    }
}
