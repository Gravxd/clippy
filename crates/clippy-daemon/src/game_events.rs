//! `POST /events/game`: bookmarks and clips requested by in-game integrations such as the
//! `clippy_fivem` resource. Requests come from untrusted web content (CEF/NUI pages), so they
//! can only ever bookmark or clip, within the player's rules and the limits below.

use crate::buffer::ClipExtras;
use chrono::Local;
use clippy_core::config::{GameEventAction, GameEventSettings};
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
const MIN_CLIP_COOLDOWN_SECS: u32 = 5;
const MAX_CLIP_COOLDOWN_SECS: u32 = 300;
const CLIP_HARD_WINDOW: Duration = Duration::from_secs(MAX_CLIP_DELAY_SECS as u64);
const HOUR: Duration = Duration::from_secs(3600);
const MAX_AGO_MS: f64 = 10_000.0;
const CLIP_SECS_RANGE: (f64, f64) = (5.0, 600.0);

pub fn is_cfx_nui_origin(origin: &str) -> bool {
    let rest = origin
        .strip_prefix("https://cfx-nui-")
        .or_else(|| origin.strip_prefix("nui://"));
    rest.is_some_and(|name| {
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
    action: String,
    clip_secs: f64,
    tags: Value,
    server: RawServer,
    context: Value,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventContext {
    pub weapon: String,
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
    /// What the player picked for this event in game, if the integration offers the choice.
    pub action: Option<GameEventAction>,
    /// Requested clip length; the configured replay length when absent.
    pub clip_secs: Option<u32>,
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
    let action = match raw.action.as_str() {
        "clip" => Some(GameEventAction::Clip),
        "bookmark" => Some(GameEventAction::Bookmark),
        _ => None,
    };
    let clip_secs = (raw.clip_secs > 0.0)
        .then(|| raw.clip_secs.clamp(CLIP_SECS_RANGE.0, CLIP_SECS_RANGE.1) as u32);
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
        action,
        clip_secs,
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

/// Enabled events drop a timeline bookmark when Full Session / Long Recording is active,
/// or save a clip in Instant Replay mode. Off in Clippy always stays off.
pub fn resolve_action(
    ev: &GameEvent,
    settings: &GameEventSettings,
    long_recording: bool,
) -> GameEventAction {
    if settings.action_for(&ev.event) == GameEventAction::Off {
        return GameEventAction::Off;
    }
    if long_recording {
        GameEventAction::Bookmark
    } else {
        GameEventAction::Clip
    }
}

/// Bookmark note such as `Headshot · Pistol · vs #12 · Mission Row` (IDs only, never player names).
pub fn bookmark_note(ev: &GameEvent, settings: &GameEventSettings) -> String {
    if !settings.store_context_notes {
        return ev.label.clone();
    }
    let ctx = &ev.context;
    let mut parts = vec![ev.label.clone()];
    if !ctx.weapon.is_empty() {
        parts.push(ctx.weapon.clone());
    }
    if let Some(id) = ctx.other_id {
        parts.push(format!("vs #{id}"));
    }
    if !ev.note.is_empty() {
        parts.push(ev.note.clone());
    }
    if !ctx.zone.is_empty() {
        parts.push(ctx.zone.clone());
    }
    parts.join(" · ")
}

/// Rate limits for one IPC thread. Clip windows mirror [`PendingEventClip`] so a burst of
/// clip-worthy events becomes a single clip, and further clips wait for the configured cooldown
/// and hourly safety cap (excess clips are downgraded to bookmarks, never dropped).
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
    pub fn clip(
        &mut self,
        now: Instant,
        delay: Duration,
        cooldown: Duration,
        max_per_hour: u32,
    ) -> Option<bool> {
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
        let cooldown_ok = self
            .clip_starts
            .back()
            .map_or(true, |t| now.saturating_duration_since(*t) >= cooldown);
        if !cooldown_ok || self.clip_starts.len() >= max_per_hour as usize {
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

pub fn clip_cooldown(settings: &GameEventSettings) -> Duration {
    Duration::from_secs(
        settings
            .clip_cooldown_secs
            .clamp(MIN_CLIP_COOLDOWN_SECS, MAX_CLIP_COOLDOWN_SECS) as u64,
    )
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
    first_at: Instant,
    last_at: Instant,
    pub events: Vec<GameEvent>,
}

impl PendingEventClip {
    pub fn new(ev: GameEvent, now: Instant, delay: Duration) -> Self {
        let hard_deadline = now + CLIP_HARD_WINDOW;
        Self {
            deadline: (now + delay).min(hard_deadline),
            hard_deadline,
            first_at: now,
            last_at: now,
            events: vec![ev],
        }
    }

    pub fn join(&mut self, ev: GameEvent, now: Instant, delay: Duration) {
        self.deadline = (now + delay).min(self.hard_deadline);
        self.last_at = now;
        self.events.push(ev);
    }

    /// Longest requested length, stretched so the first event keeps its lead-up when others joined.
    /// `None` keeps the configured replay length.
    pub fn clip_secs(&self) -> Option<u32> {
        let longest = self
            .events
            .iter()
            .map(|e| e.clip_secs)
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .max()?;
        let span = self.last_at.saturating_duration_since(self.first_at);
        Some(longest + span.as_secs_f64().ceil() as u32)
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

pub fn clip_extras(events: &[GameEvent], settings: &GameEventSettings) -> ClipExtras {
    ClipExtras {
        title_override: settings.rename_clips.then(|| clip_title(events)).flatten(),
        clip_type_override: Some("event".to_string()),
        play_sound: Some(settings.play_sound),
        tags: Vec::new(),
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
        assert!(is_cfx_nui_origin("nui://clippy_fivem"));
        assert!(!is_cfx_nui_origin("http://cfx-nui-x"));
        assert!(!is_cfx_nui_origin("https://cfx-nui-x.evil.com"));
        assert!(!is_cfx_nui_origin("nui://x.evil.com"));
        assert!(!is_cfx_nui_origin("https://cfx-nui-"));
        assert!(!is_cfx_nui_origin("nui://"));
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
        let cooldown = Duration::from_secs(20);
        let mut lim = EventLimiter::new(t0);
        assert_eq!(lim.clip(t0, delay, cooldown, 2), Some(true));
        assert_eq!(lim.clip(t0 + Duration::from_secs(3), delay, cooldown, 2), Some(false));
        assert_eq!(lim.clip(t0 + Duration::from_secs(12), delay, cooldown, 2), None);
        assert_eq!(lim.clip(t0 + Duration::from_secs(20), delay, cooldown, 2), Some(true));
        assert_eq!(lim.clip(t0 + Duration::from_secs(60), delay, cooldown, 2), None);
        assert_eq!(
            lim.clip(t0 + HOUR + Duration::from_secs(1), delay, cooldown, 2),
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
    fn requested_action_and_length_are_parsed_and_clamped() {
        let ev = parse_event(br#"{"event":"kill","action":"clip","clip_secs":15}"#).unwrap();
        assert_eq!(ev.action, Some(GameEventAction::Clip));
        assert_eq!(ev.clip_secs, Some(15));
        let ev = parse_event(br#"{"event":"kill","action":"delete","clip_secs":1e9}"#).unwrap();
        assert_eq!(ev.action, None);
        assert_eq!(ev.clip_secs, Some(600));
        let ev = parse_event(br#"{"event":"kill","clip_secs":-4}"#).unwrap();
        assert_eq!(ev.clip_secs, None);
        assert_eq!(event("kill").action, None);
        assert_eq!(event("kill").clip_secs, None);
    }

    #[test]
    fn requested_action_overrides_rules_but_never_off() {
        let mut settings = GameEventSettings::default();
        let ev = event("kill");
        // Enabled events save a clip in Instant Replay mode, or bookmark during Full Session Recording.
        assert_eq!(resolve_action(&ev, &settings, false), GameEventAction::Clip);
        assert_eq!(resolve_action(&ev, &settings, true), GameEventAction::Bookmark);
        settings.rules.insert("kill".into(), GameEventAction::Off);
        assert_eq!(resolve_action(&ev, &settings, false), GameEventAction::Off);
        assert_eq!(resolve_action(&ev, &settings, true), GameEventAction::Off);
    }

    #[test]
    fn joined_clips_keep_the_first_event_in_frame() {
        let t0 = Instant::now();
        let delay = Duration::from_secs(4);
        let short = |secs| {
            let mut ev = event("kill");
            ev.clip_secs = secs;
            ev
        };
        let mut pending = PendingEventClip::new(short(Some(15)), t0, delay);
        assert_eq!(pending.clip_secs(), Some(15));
        pending.join(short(Some(15)), t0 + Duration::from_millis(3500), delay);
        assert_eq!(pending.clip_secs(), Some(19));
        pending.join(short(None), t0 + Duration::from_secs(5), delay);
        assert_eq!(pending.clip_secs(), None);
    }

    #[test]
    fn rule_resolution_uses_builtin_custom_and_default() {
        let mut settings = GameEventSettings::default();
        assert_eq!(settings.action_for("kill"), GameEventAction::Clip);
        assert_eq!(settings.action_for("headshot"), GameEventAction::Clip);
        assert_eq!(settings.action_for("death"), GameEventAction::Clip);
        assert_eq!(settings.action_for("downed"), GameEventAction::Clip);
        settings.rules.insert("death".into(), GameEventAction::Off);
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
            "Headshot · Pistol · vs #12 · Mission Row"
        );
        settings.store_context_notes = false;
        assert_eq!(bookmark_note(&ev, &settings), "Headshot");

        let extras = clip_extras(std::slice::from_ref(&ev), &settings);
        assert_eq!(
            extras.title_override.as_deref(),
            Some("Headshot · Pistol · Example RP")
        );
        assert_eq!(extras.clip_type_override.as_deref(), Some("event"));
        assert_eq!(extras.play_sound, Some(true));
        assert!(extras.tags.is_empty());

        let kill = event("kill");
        let triple = clip_extras(&[kill.clone(), kill.clone(), kill], &settings);
        assert_eq!(triple.title_override.as_deref(), Some("3× Kill"));

        settings.rename_clips = false;
        settings.play_sound = false;
        let plain = clip_extras(&[ev], &settings);
        assert!(plain.title_override.is_none());
        assert_eq!(plain.play_sound, Some(false));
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
