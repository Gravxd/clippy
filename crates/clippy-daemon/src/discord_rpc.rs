use clippy_core::config::AppConfig;
use clippy_core::media::new_hidden_cmd;
use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::{debug, info, warn};
use uuid::Uuid;

pub const DISCORD_APP_ID: &str = "1582607022485151859";
const CLIPPY_LOGO_URL: &str =
    "https://raw.githubusercontent.com/Gravxd/clippy/main/docs/logo.png";
const CLIPPY_DOWNLOAD_URL: &str = "https://github.com/Gravxd/clippy";

/// Fast built-in Discord Application ID table for popular PC games so first launch
/// resolves official Discord CDN art with a single tiny `/rpc` request.
const KNOWN_DISCORD_GAMES: &[(&str, &str)] = &[
    ("rocketleague.exe", "356877880938070016"),
    ("valorant-win64-shipping.exe", "700136079562375258"),
    ("valorant.exe", "700136079562375258"),
    ("cs2.exe", "1158877933042143272"),
    ("gta5.exe", "1402418714716143646"),
    ("gta5_enhanced.exe", "1402418714716143646"),
    ("fivem.exe", "382624125287399424"),
    ("fivem_gtaprocess.exe", "382624125287399424"),
    ("fortniteclient-win64-shipping.exe", "1402418703554842694"),
    ("leagueclientux.exe", "1402418696126992445"),
    ("league of legends.exe", "1402418696126992445"),
    ("minecraft.windows.exe", "1402418491272986635"),
    ("minecraft.exe", "1402418491272986635"),
    ("r5apex.exe", "542075586886107149"),
    ("r5apex_dx12.exe", "542075586886107149"),
    ("rustclient.exe", "1402418594532298837"),
    ("rust.exe", "1402418594532298837"),
    ("robloxplayerbeta.exe", "363445589247131668"),
    ("marvel-win64-shipping.exe", "1314395942253756416"),
    ("marvel.exe", "1314395942253756416"),
    ("cyberpunk2077.exe", "787443973538971748"),
    ("eldenring.exe", "1402418436809953330"),
    ("escapefromtarkov.exe", "406637848297472017"),
    ("overwatch.exe", "356875221078245376"),
    ("rainbowsix.exe", "356876590342340608"),
    ("rainbowsix_be.exe", "356876590342340608"),
    ("rainbowsix_vulkan.exe", "356876590342340608"),
    ("deadbydaylight-win64-shipping.exe", "357607133254254632"),
    ("deadbydaylight.exe", "357607133254254632"),
    ("destiny2.exe", "372438022647578634"),
    ("cod.exe", "1445181071103627284"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct PresenceDesired {
    enabled: bool,
    game_name: Option<String>,
    process_name: Option<String>,
    game_pid: Option<u32>,
    paused: bool,
}

enum RpcMsg {
    Update(PresenceDesired),
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedGameArt {
    app_id: String,
    #[serde(default)]
    icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct DetectableIndex {
    updated_unix: u64,
    by_exe: HashMap<String, String>,
    by_name: HashMap<String, String>,
}

pub struct DiscordRpcHandle {
    tx: Sender<RpcMsg>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl DiscordRpcHandle {
    pub fn spawn() -> Self {
        let (tx, rx) = unbounded();
        let thread = std::thread::spawn(move || rpc_worker(rx));
        Self {
            tx,
            thread: Some(thread),
        }
    }

    pub fn update(
        &self,
        enabled: bool,
        game_name: Option<&str>,
        process_name: Option<&str>,
        game_pid: Option<u32>,
        paused: bool,
    ) {
        let _ = self.tx.send(RpcMsg::Update(PresenceDesired {
            enabled,
            game_name: game_name.map(String::from),
            process_name: process_name.map(String::from),
            game_pid,
            paused,
        }));
    }

    pub fn stop(mut self) {
        let _ = self.tx.send(RpcMsg::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_real_game(game_name: Option<&str>, process_name: Option<&str>) -> bool {
    let Some(g) = game_name else {
        return false;
    };
    let Some(p) = process_name else {
        return false;
    };
    !g.is_empty()
        && !g.eq_ignore_ascii_case("desktop")
        && !p.is_empty()
        && !p.eq_ignore_ascii_case("desktop")
}

/// Normalize process names (e.g. `FiveM_b3095_GTAProcess.exe` -> `fivem_gtaprocess.exe`)
fn normalize_exe_key(exe: &str) -> String {
    let base = exe
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe)
        .trim()
        .to_lowercase();
    if base.starts_with("fivem") && base.ends_with(".exe") {
        return "fivem_gtaprocess.exe".to_string();
    }
    base
}

fn cache_path(name: &str) -> PathBuf {
    let dir = AppConfig::cache_dir();
    let _ = fs::create_dir_all(&dir);
    dir.join(name)
}

fn system32_curl() -> PathBuf {
    std::env::var("SYSTEMROOT")
        .map(|r| PathBuf::from(r).join("System32").join("curl.exe"))
        .unwrap_or_else(|_| PathBuf::from("curl.exe"))
}

fn curl_get_json(url: &str, timeout_secs: u32) -> Option<String> {
    let out = new_hidden_cmd(system32_curl())
        .args([
            "-fsSL",
            "--max-time",
            &timeout_secs.to_string(),
            "-H",
            "User-Agent: Clippy-Desktop/1.0",
            url,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn fetch_discord_icon_url(app_id: &str) -> Option<String> {
    let url = format!("https://discord.com/api/v10/applications/{app_id}/rpc");
    let raw = curl_get_json(&url, 6)?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let icon = val.get("icon").and_then(|v| v.as_str()).filter(|s| !s.is_empty())?;
    Some(format!(
        "https://cdn.discordapp.com/app-icons/{app_id}/{icon}.png?size=256"
    ))
}

fn load_or_refresh_detectable_index() -> DetectableIndex {
    let path = cache_path("discord-detectable-index.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(idx) = serde_json::from_str::<DetectableIndex>(&raw) {
            // Refresh at most once every 14 days
            if now_unix().saturating_sub(idx.updated_unix) < 14 * 24 * 3600
                && !idx.by_exe.is_empty()
            {
                return idx;
            }
        }
    }

    let Some(raw) = curl_get_json("https://discord.com/api/v10/applications/detectable", 15) else {
        return DetectableIndex::default();
    };
    let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
        return DetectableIndex::default();
    };

    let mut idx = DetectableIndex {
        updated_unix: now_unix(),
        by_exe: HashMap::new(),
        by_name: HashMap::new(),
    };

    for item in arr {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
            idx.by_name
                .entry(name.trim().to_lowercase())
                .or_insert_with(|| id.to_string());
        }
        if let Some(exes) = item.get("executables").and_then(|v| v.as_array()) {
            for e in exes {
                if e.get("os").and_then(|v| v.as_str()) != Some("win32") {
                    continue;
                }
                if let Some(exe_name) = e.get("name").and_then(|v| v.as_str()) {
                    let base = exe_name
                        .rsplit(['\\', '/'])
                        .next()
                        .unwrap_or(exe_name)
                        .trim()
                        .to_lowercase();
                    if !base.is_empty() {
                        idx.by_exe.entry(base).or_insert_with(|| id.to_string());
                    }
                }
            }
        }
    }

    if let Ok(serialized) = serde_json::to_string(&idx) {
        let _ = fs::write(&path, serialized);
    }
    idx
}

struct ArtResolver {
    cache: HashMap<String, CachedGameArt>,
    cache_file: PathBuf,
    detectable: Option<DetectableIndex>,
}

impl ArtResolver {
    fn load() -> Self {
        let cache_file = cache_path("discord-game-art.json");
        let cache = fs::read_to_string(&cache_file)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        Self {
            cache,
            cache_file,
            detectable: None,
        }
    }

    fn save(&self) {
        if let Ok(raw) = serde_json::to_string_pretty(&self.cache) {
            let _ = fs::write(&self.cache_file, raw);
        }
    }

    /// Resolves the official Discord CDN square game icon for a game exe/name.
    /// Returns `None` if no verified official game icon exists (so Clippy never
    /// overwrites Discord's activity with a broken or generic placeholder).
    fn resolve_icon(&mut self, process_name: &str, game_name: &str) -> Option<String> {
        let exe_key = normalize_exe_key(process_name);

        // 1. Instant built-in table check (zero bulk download needed)
        let known_id = KNOWN_DISCORD_GAMES
            .iter()
            .find(|(k, _)| *k == exe_key)
            .map(|(_, id)| (*id).to_string());

        if let Some(entry) = self.cache.get(&exe_key) {
            if known_id.as_deref().is_none_or(|id| entry.app_id == id) {
                return entry.icon_url.clone();
            }
        }

        let mut app_id = known_id;

        // 2. Fallback to cached Discord detectable-games index (25,000+ games)
        if app_id.is_none() {
            let idx = self
                .detectable
                .get_or_insert_with(load_or_refresh_detectable_index);
            app_id = idx
                .by_exe
                .get(&exe_key)
                .cloned()
                .or_else(|| idx.by_name.get(&game_name.trim().to_lowercase()).cloned());
        }

        let Some(found_id) = app_id else {
            return None;
        };

        let icon_url = fetch_discord_icon_url(&found_id);
        if icon_url.is_some() {
            self.cache.insert(
                exe_key,
                CachedGameArt {
                    app_id: found_id,
                    icon_url: icon_url.clone(),
                },
            );
            self.save();
        }
        icon_url
    }
}

struct DiscordPipe {
    file: File,
}

impl DiscordPipe {
    fn connect(client_id: &str) -> Option<Self> {
        for idx in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{idx}");
            if let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&path) {
                let handshake = serde_json::json!({
                    "v": 1,
                    "client_id": client_id,
                });
                if write_ipc_frame(&mut file, 0, &handshake).is_ok()
                    && read_ipc_frame(&mut file).is_ok()
                {
                    info!("connected Discord Rich Presence on {path}");
                    return Some(Self { file });
                }
            }
        }
        None
    }

    fn set_activity(
        &mut self,
        pid: u32,
        activity: Option<serde_json::Value>,
    ) -> std::io::Result<()> {
        let payload = serde_json::json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid,
                "activity": activity,
            },
            "nonce": Uuid::new_v4().to_string(),
        });
        write_ipc_frame(&mut self.file, 1, &payload)?;
        let (_, reply) = read_ipc_frame(&mut self.file)?;
        if let Ok(text) = std::str::from_utf8(&reply) {
            if text.contains("\"ERROR\"") {
                warn!("Discord SET_ACTIVITY returned error: {text}");
            }
        }
        Ok(())
    }
}

fn write_ipc_frame(file: &mut File, opcode: u32, payload: &serde_json::Value) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(payload)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    file.write_all(&header)?;
    file.write_all(&bytes)?;
    file.flush()
}

fn read_ipc_frame(file: &mut File) -> std::io::Result<(u32, Vec<u8>)> {
    let mut header = [0u8; 8];
    file.read_exact(&mut header)?;
    let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > 2 * 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "discord ipc frame too large",
        ));
    }
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)?;
    Ok((opcode, buf))
}

fn rpc_worker(rx: Receiver<RpcMsg>) {
    let mut pipe: Option<DiscordPipe> = None;
    let mut resolver = ArtResolver::load();
    let mut desired = PresenceDesired {
        enabled: true,
        game_name: None,
        process_name: None,
        game_pid: None,
        paused: false,
    };
    let mut session_game_key: Option<String> = None;
    let mut session_start_unix: u64 = now_unix();
    let mut last_pid: u32 = std::process::id();
    let mut active_sent = false;
    let mut last_heartbeat = std::time::Instant::now();

    loop {
        let mut is_heartbeat = false;
        let currently_active = desired.enabled
            && !desired.paused
            && is_real_game(desired.game_name.as_deref(), desired.process_name.as_deref());
        // Block indefinitely (0 wakeups/sec) when idle on desktop; heartbeat every 15s while a game is active.
        let recv_res = if currently_active {
            rx.recv_timeout(Duration::from_secs(15))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let should_apply = match recv_res {
            Ok(RpcMsg::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(p) = pipe.as_mut() {
                    let _ = p.set_activity(last_pid, None);
                }
                break;
            }
            Ok(RpcMsg::Update(next)) => {
                let changed = next != desired;
                desired = next;
                if changed {
                    true
                } else if last_heartbeat.elapsed() >= Duration::from_secs(15) {
                    is_heartbeat = true;
                    desired.enabled
                        && !desired.paused
                        && is_real_game(
                            desired.game_name.as_deref(),
                            desired.process_name.as_deref(),
                        )
                } else {
                    false
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                is_heartbeat = true;
                desired.enabled
                    && !desired.paused
                    && is_real_game(desired.game_name.as_deref(), desired.process_name.as_deref())
            }
        };

        if !should_apply {
            continue;
        }
        last_heartbeat = std::time::Instant::now();

        let want_active = desired.enabled
            && !desired.paused
            && is_real_game(desired.game_name.as_deref(), desired.process_name.as_deref());

        if !want_active {
            session_game_key = None;
            if active_sent {
                if let Some(p) = pipe.as_mut() {
                    if p.set_activity(last_pid, None).is_err() {
                        pipe = None;
                    }
                }
                active_sent = false;
            }
            continue;
        }

        // Only connect & query discord.com once a local Discord IPC pipe actually exists.
        if pipe.is_none() {
            pipe = DiscordPipe::connect(DISCORD_APP_ID);
        }
        let Some(p) = pipe.as_mut() else {
            continue;
        };

        let game_name = desired.game_name.as_deref().unwrap_or("");
        let proc_name = desired.process_name.as_deref().unwrap_or("");
        let game_key = normalize_exe_key(proc_name);
        let pid = desired.game_pid.unwrap_or_else(std::process::id);

        // Preserve official game art: only display Clippy Rich Presence when we have
        // a verified official game icon URL so we never break/replace game pictures.
        let Some(game_icon_url) = resolver.resolve_icon(proc_name, game_name) else {
            debug!("skipping Discord Rich Presence for {game_name} ({proc_name}) — no verified game art");
            if active_sent {
                if p.set_activity(last_pid, None).is_err() {
                    pipe = None;
                }
                active_sent = false;
            }
            continue;
        };

        if session_game_key.as_deref() != Some(&game_key) {
            session_game_key = Some(game_key);
            session_start_unix = now_unix();
        }

        // status_display_type = 2 displays `details` (the actual game name) in Discord's
        // member list instead of "Clippy", while the profile card shows official game art,
        // the Clippy badge, and the Download Clippy button.
        let activity = serde_json::json!({
            "type": 0,
            "status_display_type": 2,
            "details": game_name,
            "state": "Clipping with Clippy",
            "timestamps": {
                "start": session_start_unix,
            },
            "assets": {
                "large_image": game_icon_url,
                "large_text": game_name,
                "small_image": CLIPPY_LOGO_URL,
                "small_text": "Clippy",
            },
            "buttons": [
                {
                    "label": "Download Clippy",
                    "url": CLIPPY_DOWNLOAD_URL,
                }
            ],
        });

        match p.set_activity(pid, Some(activity.clone())) {
            Ok(()) => {
                last_pid = pid;
                if !active_sent || !is_heartbeat {
                    info!("updated Discord Rich Presence: {game_name} (pid={pid})");
                }
                active_sent = true;
            }
            Err(e) => {
                warn!("Discord Rich Presence pipe closed ({e}); attempting immediate reconnect");
                pipe = DiscordPipe::connect(DISCORD_APP_ID);
                if let Some(fresh) = pipe.as_mut() {
                    if fresh.set_activity(pid, Some(activity)).is_ok() {
                        last_pid = pid;
                        active_sent = true;
                        info!("reconnected Discord Rich Presence: {game_name} (pid={pid})");
                    } else {
                        pipe = None;
                        active_sent = false;
                    }
                } else {
                    active_sent = false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_fivem_and_paths() {
        assert_eq!(normalize_exe_key("FiveM_b3095_GTAProcess.exe"), "fivem_gtaprocess.exe");
        assert_eq!(normalize_exe_key("C:\\Games\\RocketLeague.exe"), "rocketleague.exe");
        assert!(!is_real_game(Some("Desktop"), Some("desktop")));
        assert!(is_real_game(Some("Rocket League"), Some("RocketLeague.exe")));
        let fivem_id = KNOWN_DISCORD_GAMES.iter().find(|(k, _)| *k == "fivem_gtaprocess.exe").map(|(_, id)| *id);
        let gta_id = KNOWN_DISCORD_GAMES.iter().find(|(k, _)| *k == "gta5.exe").map(|(_, id)| *id);
        assert_eq!(fivem_id, Some("382624125287399424"));
        assert_ne!(fivem_id, gta_id);
    }
}
