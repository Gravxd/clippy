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
        let already_ready_version: Option<String> = {
            let cur = self.state.lock();
            match &*cur {
                UpdateState::Checking | UpdateState::Downloading { .. } => return,
                UpdateState::Ready { version, .. } => Some(version.clone()),
                _ => None,
            }
        };

        // Clean up any leftover *.old files from a previous locked-file swap
        cleanup_old_binaries();

        let state = self.state.clone();
        let downloaded_zip = self.downloaded_zip.clone();
        let mgr = UpdaterManager {
            state,
            downloaded_zip,
        };

        tauri::async_runtime::spawn(async move {
            if already_ready_version.is_none() {
                mgr.set_state(&app, UpdateState::Checking);
            }

            let client = match reqwest::Client::builder()
                .user_agent(format!("Clippy/{CURRENT_VERSION}"))
                .timeout(std::time::Duration::from_secs(12))
                .build()
            {
                Ok(c) => c,
                Err(e) => {
                    if already_ready_version.is_none() {
                        mgr.set_state(
                            &app,
                            UpdateState::Error {
                                message: e.to_string(),
                            },
                        );
                    }
                    return;
                }
            };

            let cache_bust = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let manifest_url = format!("{UPDATE_MANIFEST_URL}?t={cache_bust}");

            let resp = match client
                .get(&manifest_url)
                .header("Cache-Control", "no-cache")
                .send()
                .await
            {
                Ok(r) => r,
                Err(_) => {
                    // Offline or private repo without public release yet — stay quiet
                    if already_ready_version.is_none() {
                        mgr.set_state(
                            &app,
                            UpdateState::UpToDate {
                                current_version: CURRENT_VERSION.to_string(),
                            },
                        );
                    }
                    return;
                }
            };

            if !resp.status().is_success() {
                if already_ready_version.is_none() {
                    mgr.set_state(
                        &app,
                        UpdateState::UpToDate {
                            current_version: CURRENT_VERSION.to_string(),
                        },
                    );
                }
                return;
            }

            let manifest: ReleaseManifest = match resp.json().await {
                Ok(m) => m,
                Err(_) => {
                    if already_ready_version.is_none() {
                        mgr.set_state(
                            &app,
                            UpdateState::UpToDate {
                                current_version: CURRENT_VERSION.to_string(),
                            },
                        );
                    }
                    return;
                }
            };

            if !should_download_update(
                &manifest.version,
                CURRENT_VERSION,
                already_ready_version.as_deref(),
            ) {
                if already_ready_version.is_none() {
                    mgr.set_state(
                        &app,
                        UpdateState::UpToDate {
                            current_version: CURRENT_VERSION.to_string(),
                        },
                    );
                }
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

            // Safety guard: parse URL strictly (rejects `..` traversal) and require SHA-256 hash.
            if !is_safe_version_string(&manifest.version)
                || !is_safe_release_url(&manifest.url)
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

            // Stream download into cache/updates/clippy-<version>.zip with SHA-256 verification.
            // Use connect + per-read timeouts (no total timeout) so slower connections never fail.
            let download_client = match reqwest::Client::builder()
                .user_agent(format!("Clippy/{CURRENT_VERSION}"))
                .connect_timeout(std::time::Duration::from_secs(15))
                .read_timeout(std::time::Duration::from_secs(30))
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
            let dl_resp = match download_client.get(&manifest.url).send().await {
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
                if let Err(e) = file.write_all(&chunk) {
                    let _ = fs::remove_file(&dl_path);
                    mgr.set_state(
                        &app,
                        UpdateState::Error {
                            message: format!("Could not write update file: {e}"),
                        },
                    );
                    return;
                }
                hasher.update(&chunk);
                transferred += chunk.len() as u64;
                let pct = (transferred * 100)
                    .checked_div(total)
                    .unwrap_or(0)
                    .min(100) as u8;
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

            let prev_zip = {
                let mut slot = mgr.downloaded_zip.lock();
                slot.replace(dl_path)
            };
            if let Some(old_path) = prev_zip {
                if old_path != updates_dir.join(format!("clippy-{}.zip", manifest.version)) {
                    let _ = fs::remove_file(old_path);
                }
            }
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

        // Ask background recorder to shut down gracefully (with IPC auth token).
        if let Ok(client) = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(1500))
            .build()
        {
            let mut req = client
                .post(format!("http://{DAEMON_IPC_ADDR}/command"))
                .json(&DaemonCommand::Shutdown);
            if let Some(tok) = AppConfig::read_ipc_token() {
                req = req.header("X-Clippy-Token", tok);
            }
            let _ = req.send().await;
        }

        let updates_dir = AppConfig::cache_dir().join("updates");
        let stage_dir = updates_dir.join("stage");
        let helper_ps1 = updates_dir.join("apply-update.ps1");
        // Write with UTF-8 BOM so Windows PowerShell 5.1 handles non-ASCII usernames safely,
        // and wrap extract/copy in try/finally so Clippy always relaunches even on failure.
        let script = format!(
            "\u{FEFF}$ErrorActionPreference = 'Stop'
$zip = '{}'
$stage = '{}'
$dest = '{}'
$bgExe = '{}'
$uiExe = '{}'

try {{
    for ($i = 0; $i -lt 50; $i++) {{
        $p = Get-Process -Name 'clippy-ui','clippy-background','clippy-daemon' -ErrorAction SilentlyContinue
        if (-not $p) {{ break }}
        if ($i -ge 25) {{ $p | Stop-Process -Force -ErrorAction SilentlyContinue }}
        Start-Sleep -Milliseconds 200
    }}
    # Let Windows / Defender release executable file handles before swapping binaries
    Start-Sleep -Milliseconds 450

    if (Test-Path -LiteralPath $stage) {{ Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue }}
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    Expand-Archive -LiteralPath $zip -DestinationPath $stage -Force

    $allCopied = $true
    Get-ChildItem -LiteralPath $stage -File | ForEach-Object {{
        $target = Join-Path $dest $_.Name
        $copied = $false
        for ($try = 0; $try -lt 15; $try++) {{
            try {{
                Copy-Item -LiteralPath $_.FullName -Destination $target -Force -ErrorAction Stop
                $copied = $true
                break
            }} catch {{
                # On Windows, renaming a locked exe lets us place the new binary cleanly
                if ($try -ge 4 -and (Test-Path -LiteralPath $target)) {{
                    try {{
                        $oldPath = \"$target.old\"
                        if (Test-Path -LiteralPath $oldPath) {{ Remove-Item -LiteralPath $oldPath -Force -ErrorAction SilentlyContinue }}
                        Move-Item -LiteralPath $target -Destination $oldPath -Force -ErrorAction Stop
                        Copy-Item -LiteralPath $_.FullName -Destination $target -Force -ErrorAction Stop
                        $copied = $true
                        break
                    }} catch {{}}
                }}
                Start-Sleep -Milliseconds 250
            }}
        }}
        if (-not $copied) {{ $allCopied = $false }}
    }}

    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    if ($allCopied) {{
        Remove-Item -LiteralPath $zip -Force -ErrorAction SilentlyContinue
    }}
}} finally {{
    if (Test-Path -LiteralPath $bgExe) {{ Start-Process -FilePath $bgExe }}
    Start-Sleep -Milliseconds 400
    if (Test-Path -LiteralPath $uiExe) {{ Start-Process -FilePath $uiExe }}
}}
",
            zip_path.to_string_lossy().replace('\'', "''"),
            stage_dir.to_string_lossy().replace('\'', "''"),
            install_dir.to_string_lossy().replace('\'', "''"),
            install_dir
                .join("clippy-background.exe")
                .to_string_lossy()
                .replace('\'', "''"),
            install_dir
                .join("clippy-ui.exe")
                .to_string_lossy()
                .replace('\'', "''"),
        );

        fs::write(&helper_ps1, script.as_bytes()).map_err(|e| e.to_string())?;

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let ps_exe = std::env::var("SYSTEMROOT")
                .map(|r| {
                    PathBuf::from(r)
                        .join("System32")
                        .join("WindowsPowerShell")
                        .join("v1.0")
                        .join("powershell.exe")
                })
                .unwrap_or_else(|_| PathBuf::from("powershell.exe"));
            Command::new(ps_exe)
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

fn should_download_update(
    remote_version: &str,
    current_version: &str,
    already_ready_version: Option<&str>,
) -> bool {
    let baseline = already_ready_version.unwrap_or(current_version);
    is_newer(remote_version, baseline)
}

fn cleanup_old_binaries() {
    let Ok(cur) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = cur.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("old"))
            .unwrap_or(false)
        {
            let _ = fs::remove_file(p);
        }
    }
}

fn is_safe_version_string(v: &str) -> bool {
    let trimmed = v.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 32
        && !trimmed.contains("..")
        && trimmed.starts_with(|c: char| c.is_ascii_digit())
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

fn is_safe_release_url(raw: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(raw) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.host_str() == Some("github.com")
        && !raw.contains("..")
        && parsed
            .path()
            .starts_with("/Gravxd/clippy/releases/download/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_manifest_versions() {
        assert!(is_safe_version_string("0.1.10"));
        assert!(is_safe_version_string("1.2.3-beta.1"));
        assert!(!is_safe_version_string("../evil"));
        assert!(!is_safe_version_string("0.1.10\\..\\bad"));
        assert!(!is_safe_version_string("0.1.10/bad"));
        assert!(!is_safe_version_string(""));

        assert!(is_safe_release_url(
            "https://github.com/Gravxd/clippy/releases/download/v0.1.14/Clippy-0.1.14-win64.zip"
        ));
        assert!(!is_safe_release_url(
            "https://github.com/Gravxd/clippy/releases/download/../../evil/repo/pwn.zip"
        ));
        assert!(!is_safe_release_url(
            "http://github.com/Gravxd/clippy/releases/download/v0.1.14/x.zip"
        ));
    }

    #[test]
    fn upgrades_staged_ready_update_when_newer_release_ships() {
        // Multiple versions behind -> jumps straight to latest
        assert!(should_download_update("0.1.10", "0.1.7", None));
        // Already downloaded 0.1.8, then 0.1.10 ships -> supersedes staged 0.1.8
        assert!(should_download_update("0.1.10", "0.1.7", Some("0.1.8")));
        // Already downloaded latest 0.1.10 -> no redundant re-download
        assert!(!should_download_update("0.1.10", "0.1.7", Some("0.1.10")));
        // Already running latest
        assert!(!should_download_update("0.1.10", "0.1.10", None));
    }
}
