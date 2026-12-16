use clippy_core::config::AppConfig;
use clippy_core::ipc::{DaemonCommand, DAEMON_IPC_ADDR};
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const UPDATE_MANIFEST_URL: &str =
    "https://github.com/Gravxd/clippy/releases/latest/download/latest.json";

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate {
        current_version: String,
    },
    Available {
        version: String,
        notes: String,
    },
    Downloading {
        version: String,
        percent: u8,
        transferred: u64,
        total: u64,
    },
    Ready {
        version: String,
        notes: String,
    },
    Error {
        message: String,
    },
}

pub struct UpdaterManager {
    state: Arc<Mutex<UpdateState>>,
    downloaded_zip: Arc<Mutex<Option<PathBuf>>>,
}

impl Default for UpdaterManager {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(UpdateState::Idle)),
            downloaded_zip: Arc::new(Mutex::new(None)),
        }
    }
}

fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches('v');
    let mut parts = clean.split('.').map(|s| {
        s.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn is_newer(remote: &str, current: &str) -> bool {
    parse_semver(remote) > parse_semver(current)
}

impl UpdaterManager {
    pub fn current_state(&self) -> UpdateState {
        self.state.lock().clone()
    }

    fn set_state(&self, app: &AppHandle, next: UpdateState) {
        *self.state.lock() = next.clone();
        let _ = app.emit("update-state", next);
    }

    pub fn spawn_check(&self, app: AppHandle, auto_download: bool) {
        {
            let cur = self.state.lock();
            if matches!(
                *cur,
                UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Ready { .. }
            ) {
                return;
            }
        }

        let state = self.state.clone();
        let downloaded_zip = self.downloaded_zip.clone();
        let mgr = UpdaterManager {
            state,
            downloaded_zip,
        };

        tauri::async_runtime::spawn(async move {
            mgr.set_state(&app, UpdateState::Checking);

            let client = match reqwest::Client::builder()
                .user_agent(format!("Clippy/{CURRENT_VERSION}"))
                .timeout(std::time::Duration::from_secs(12))
                .build()
            {
                Ok(c) => c,
                Err(e) => {
                    mgr.set_state(
                        &app,
                        UpdateState::Error {
                            message: e.to_string(),
                        },
                    );
                    return;
                }
            };

            let resp = match client.get(UPDATE_MANIFEST_URL).send().await {
                Ok(r) => r,
                Err(_) => {
                    // Offline or private repo without public release yet — stay quiet as up-to-date
                    mgr.set_state(
                        &app,
                        UpdateState::UpToDate {
                            current_version: CURRENT_VERSION.to_string(),
                        },
                    );
                    return;
                }
            };

            if !resp.status().is_success() {
                mgr.set_state(
                    &app,
                    UpdateState::UpToDate {
                        current_version: CURRENT_VERSION.to_string(),
                    },
                );
                return;
            }

            let manifest: ReleaseManifest = match resp.json().await {
                Ok(m) => m,
                Err(_) => {
                    mgr.set_state(
                        &app,
                        UpdateState::UpToDate {
                            current_version: CURRENT_VERSION.to_string(),
                        },
                    );
                    return;
                }
            };

            if !is_newer(&manifest.version, CURRENT_VERSION) {
                mgr.set_state(
                    &app,
                    UpdateState::UpToDate {
                        current_version: CURRENT_VERSION.to_string(),
                    },
                );
                return;
            }

            mgr.set_state(
                &app,
                UpdateState::Available {
                    version: manifest.version.clone(),
                    notes: manifest.notes.clone(),
                },
            );

            if !auto_download {
                return;
            }

            // Safety guard: only download updates from the official GitHub Releases host with a SHA-256 hash
            if !manifest
                .url
                .starts_with("https://github.com/Gravxd/clippy/releases/download/")
                || manifest.sha256.as_deref().unwrap_or("").trim().len() != 64
            {
                mgr.set_state(
                    &app,
                    UpdateState::Error {
                        message: "Update manifest failed security validation".to_string(),
                    },
                );
                return;
            }

            // Stream download into cache/updates/clippy-<version>.zip with SHA-256 verification
            let updates_dir = AppConfig::cache_dir().join("updates");
            if let Err(e) = fs::create_dir_all(&updates_dir) {
                mgr.set_state(
                    &app,
                    UpdateState::Error {
                        message: e.to_string(),
                    },
                );
                return;
            }

            let dl_path = updates_dir.join(format!("clippy-{}.zip", manifest.version));
            let dl_resp = match client.get(&manifest.url).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    mgr.set_state(
                        &app,
                        UpdateState::Error {
                            message: format!("Update download failed (HTTP {})", r.status()),
                        },
                    );
                    return;
                }
                Err(e) => {
                    mgr.set_state(
                        &app,
                        UpdateState::Error {
                            message: format!("Update download failed: {e}"),
                        },
                    );
                    return;
                }
            };

            let total = dl_resp.content_length().unwrap_or(0);
            let mut file = match File::create(&dl_path) {
                Ok(f) => f,
                Err(e) => {
                    mgr.set_state(
                        &app,
                        UpdateState::Error {
                            message: e.to_string(),
                        },
                    );
                    return;
                }
            };

            let mut hasher = Sha256::new();
            let mut transferred = 0u64;
            let mut last_pct = 255u8;
            let mut stream = dl_resp.bytes_stream();

            while let Some(chunk_res) = stream.next().await {
                let Ok(chunk) = chunk_res else {
                    let _ = fs::remove_file(&dl_path);
                    mgr.set_state(
                        &app,
                        UpdateState::Error {
                            message: "Connection interrupted while downloading update".to_string(),
                        },
                    );
                    return;
                };
                if file.write_all(&chunk).is_err() {
                    let _ = fs::remove_file(&dl_path);
                    return;
                }
                hasher.update(&chunk);
                transferred += chunk.len() as u64;
                let pct = if total > 0 {
                    ((transferred * 100) / total).min(100) as u8
                } else {
                    0
                };
                if pct != last_pct {
                    last_pct = pct;
                    mgr.set_state(
                        &app,
                        UpdateState::Downloading {
                            version: manifest.version.clone(),
                            percent: pct,
                            transferred,
                            total,
                        },
                    );
                }
            }

            if let Some(expected) = manifest.sha256.as_ref().filter(|s| !s.is_empty()) {
                let digest = hasher.finalize();
                let actual: String = digest.iter().map(|b| format!("{b:02x}")).collect();
                if !actual.eq_ignore_ascii_case(expected.trim()) {
                    let _ = fs::remove_file(&dl_path);
                    mgr.set_state(
                        &app,
                        UpdateState::Error {
                            message: "Update checksum verification failed".to_string(),
                        },
                    );
                    return;
                }
            }

            *mgr.downloaded_zip.lock() = Some(dl_path);
            mgr.set_state(
                &app,
                UpdateState::Ready {
                    version: manifest.version,
                    notes: manifest.notes,
                },
            );
        });
    }

    /// Gracefully shuts down Clippy Background & UI, extracts the verified zip into the
    /// install folder, and relaunches Clippy cleanly.
    pub async fn install_and_restart(&self, app: &AppHandle) -> Result<(), String> {
        let zip_path = self
            .downloaded_zip
            .lock()
            .clone()
            .ok_or_else(|| "No downloaded update is ready".to_string())?;

        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let install_dir = current_exe
            .parent()
            .ok_or_else(|| "Could not determine install directory".to_string())?
            .to_path_buf();

        // Ask background recorder to shut down gracefully
        if let Ok(client) = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(800))
            .build()
        {
            let _ = client
                .post(format!("http://{DAEMON_IPC_ADDR}/command"))
                .json(&DaemonCommand::Shutdown)
                .send()
                .await;
        }

        let helper_ps1 = AppConfig::cache_dir().join("updates").join("apply-update.ps1");
        let script = format!(
            r#"
$ErrorActionPreference = 'SilentlyContinue'
for ($i = 0; $i -lt 30; $i++) {{
    $p = Get-Process -Name 'clippy-ui','clippy-background','clippy-daemon' -ErrorAction SilentlyContinue
    if (-not $p) {{ break }}
    if ($i -ge 8) {{ $p | Stop-Process -Force }}
    Start-Sleep -Milliseconds 200
}}
Expand-Archive -Path '{}' -DestinationPath '{}' -Force
Remove-Item '{}' -Force
Start-Process '{}'
Start-Sleep -Milliseconds 350
Start-Process '{}'
"#,
            zip_path.to_string_lossy().replace('\'', "''"),
            install_dir.to_string_lossy().replace('\'', "''"),
            zip_path.to_string_lossy().replace('\'', "''"),
            install_dir
                .join("clippy-background.exe")
                .to_string_lossy()
                .replace('\'', "''"),
            install_dir
                .join("clippy-ui.exe")
                .to_string_lossy()
                .replace('\'', "''"),
        );

        fs::write(&helper_ps1, script).map_err(|e| e.to_string())?;

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-WindowStyle",
                    "Hidden",
                    "-File",
                    &helper_ps1.to_string_lossy(),
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
        }

        app.exit(0);
        Ok(())
    }
}
