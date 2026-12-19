use crate::config::AppConfig;
use crate::media::{find_ffmpeg, new_hidden_cmd};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const WHISPER_BIN_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.9.2/whisper-bin-x64.zip";
pub const WHISPER_BIN_SHA256: &str =
    "49dcc16de826f20bd53d44f947a1ae49dfa81f86cad67a64d80820cb192d674a";

pub const WHISPER_MODEL_BASE_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin";
pub const WHISPER_MODEL_BASE_SHA256: &str =
    "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002";

pub const WHISPER_MODEL_SMALL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en.bin";
pub const WHISPER_MODEL_SMALL_SHA256: &str =
    "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d";

pub const WHISPER_MODEL_TURBO_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";
pub const WHISPER_MODEL_TURBO_SHA256: &str =
    "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2";

fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<()> {
    let mut file = fs::File::open(path)
        .with_context(|| format!("failed opening {} for SHA-256 verification", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !actual.eq_ignore_ascii_case(expected_hex) {
        bail!(
            "SHA-256 integrity check failed for {} (expected {}, got {})",
            path.display(),
            expected_hex,
            actual
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleWord {
    pub text: String,
    pub start_secs: f64,
    pub end_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleStyle {
    pub enabled: bool,
    pub preset: String,
    pub font_family: String,
    pub highlight_color: String,
    pub text_color: String,
    pub font_size: u32,
    pub position_y: u32,
    pub words_per_line: usize,
    pub uppercase: bool,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "capcut_pop".to_string(),
            font_family: "Arial Black".to_string(),
            highlight_color: "#FACC15".to_string(),
            text_color: "#FFFFFF".to_string(),
            font_size: 46,
            position_y: 78,
            words_per_line: 3,
            uppercase: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleExportPayload {
    pub words: Vec<SubtitleWord>,
    pub style: SubtitleStyle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhisperStatus {
    pub installed: bool,
    pub binary_ready: bool,
    pub model_ready: bool,
}

pub fn whisper_dir() -> PathBuf {
    AppConfig::app_data_dir().join("whisper")
}

pub fn find_whisper_cli() -> Option<PathBuf> {
    let dir = whisper_dir();
    for candidate in [
        dir.join("whisper-cli.exe"),
        dir.join("Release").join("whisper-cli.exe"),
        dir.join("main.exe"),
    ] {
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn whisper_model_path(model_tier: &str) -> PathBuf {
    let filename = if model_tier.eq_ignore_ascii_case("turbo") {
        "ggml-large-v3-turbo-q5_0.bin"
    } else if model_tier.eq_ignore_ascii_case("small") {
        "ggml-small.en.bin"
    } else {
        "ggml-base.en.bin"
    };
    whisper_dir().join(filename)
}

pub fn get_whisper_status() -> WhisperStatus {
    let binary_ready = find_whisper_cli().is_some();
    let model_ready = whisper_model_path("base").exists()
        || whisper_model_path("small").exists()
        || whisper_model_path("turbo").exists();
    WhisperStatus {
        installed: binary_ready && model_ready,
        binary_ready,
        model_ready,
    }
}

/// Returns `(whisper_cli, model_path)` for the fastest locally installed Whisper model,
/// used for low-latency offline voice-trigger verification without extra downloads.
pub fn find_fastest_whisper_pair() -> Option<(PathBuf, PathBuf)> {
    let cli = find_whisper_cli()?;
    let dir = whisper_dir();
    for name in [
        "ggml-tiny.en.bin",
        "ggml-base.en.bin",
        "ggml-small.en.bin",
        "ggml-large-v3-turbo-q5_0.bin",
    ] {
        let p = dir.join(name);
        if p.exists() {
            return Some((cli, p));
        }
    }
    None
}

/// Ensures local `whisper-cli.exe` and the selected English model (`base` or `small`) are
/// installed on-demand inside `%APPDATA%\Clippy\Clippy\data\whisper`.
pub fn ensure_whisper_installed(model_tier: &str) -> Result<(PathBuf, PathBuf)> {
    let dir = whisper_dir();
    fs::create_dir_all(&dir)?;

    if find_whisper_cli().is_none() {
        let zip_path = dir.join("whisper-bin-x64.zip");
        let dl_ps = format!(
            "$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing",
            WHISPER_BIN_URL,
            zip_path.to_string_lossy().replace('\'', "''"),
        );
        let out = new_hidden_cmd("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &dl_ps])
            .output()
            .context("failed downloading Whisper engine")?;
        if !out.status.success() || !zip_path.exists() {
            let _ = fs::remove_file(&zip_path);
            bail!(
                "Whisper download failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        if let Err(e) = verify_file_sha256(&zip_path, WHISPER_BIN_SHA256) {
            let _ = fs::remove_file(&zip_path);
            return Err(e);
        }
        let unzip_ps = format!(
            "$ProgressPreference='SilentlyContinue'; Expand-Archive -Path '{}' -DestinationPath '{}' -Force; Remove-Item '{}' -Force",
            zip_path.to_string_lossy().replace('\'', "''"),
            dir.to_string_lossy().replace('\'', "''"),
            zip_path.to_string_lossy().replace('\'', "''"),
        );
        let uout = new_hidden_cmd("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &unzip_ps])
            .output()
            .context("failed extracting Whisper engine")?;
        if !uout.status.success() {
            let _ = fs::remove_file(&zip_path);
            bail!(
                "Whisper extraction failed: {}",
                String::from_utf8_lossy(&uout.stderr)
            );
        }
    }

    let model = whisper_model_path(model_tier);
    let (model_url, model_sha) = if model_tier.eq_ignore_ascii_case("turbo") {
        (WHISPER_MODEL_TURBO_URL, WHISPER_MODEL_TURBO_SHA256)
    } else if model_tier.eq_ignore_ascii_case("small") {
        (WHISPER_MODEL_SMALL_URL, WHISPER_MODEL_SMALL_SHA256)
    } else {
        (WHISPER_MODEL_BASE_URL, WHISPER_MODEL_BASE_SHA256)
    };
    if !model.exists() {
        let tmp_model = dir.join(format!("{}.part", model.file_name().unwrap_or_default().to_string_lossy()));
        let ps = format!(
            "$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing",
            model_url,
            tmp_model.to_string_lossy().replace('\'', "''"),
        );
        let out = new_hidden_cmd("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
            .output()
            .context("failed downloading Whisper model")?;
        if !out.status.success() || !tmp_model.exists() {
            let _ = fs::remove_file(&tmp_model);
            bail!(
                "Whisper model download failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        if let Err(e) = verify_file_sha256(&tmp_model, model_sha) {
            let _ = fs::remove_file(&tmp_model);
            return Err(e);
        }
        fs::rename(&tmp_model, &model).context("failed finalizing verified Whisper model")?;
    }

    let cli = find_whisper_cli()
        .ok_or_else(|| anyhow::anyhow!("whisper-cli.exe was not found after extraction"))?;
    Ok((cli, model))
}

#[derive(Deserialize)]
struct WhisperJsonOutput {
    #[serde(default)]
    transcription: Vec<WhisperSegment>,
}

#[derive(Deserialize)]
struct WhisperSegment {
    offsets: WhisperOffsets,
    text: String,
}

#[derive(Deserialize)]
struct WhisperOffsets {
    from: i64,
    to: i64,
}

fn is_noise_token(word: &str) -> bool {
    let t = word.trim();
    if t.is_empty() {
        return true;
    }
    if (t.starts_with('[') && t.ends_with(']'))
        || (t.starts_with('(') && t.ends_with(')'))
        || (t.starts_with('*') && t.ends_with('*'))
        || t.contains('♪')
    {
        return true;
    }
    let lower = t.to_lowercase();
    const HALLUCINATIONS: &[&str] = &[
        "dramatic music",
        "upbeat music",
        "music playing",
        "soft music",
        "music",
        "applause",
        "cheering",
        "laughter",
        "silence",
        "thank you for watching",
        "thanks for watching",
        "subscribe",
    ];
    if HALLUCINATIONS
        .iter()
        .any(|h| lower.trim_matches(|c: char| !c.is_alphanumeric() && c != ' ') == *h)
    {
        return true;
    }
    let alpha_num = t.chars().any(|c| c.is_alphanumeric());
    !alpha_num
}

/// Transcribes a clip's selected audio stream locally with `whisper-cli.exe` into exact
/// word-level timestamps suitable for CapCut-style animated subtitles.
pub fn transcribe_clip_subtitles(
    clip_id: &str,
    video_path: &Path,
    audio_stream_index: usize,
    model_tier: &str,
) -> Result<Vec<SubtitleWord>> {
    let (cli, model) = ensure_whisper_installed(model_tier)?;

    let tmp_dir = AppConfig::cache_dir().join("subtitles").join(clip_id);
    fs::create_dir_all(&tmp_dir)?;
    let wav_path = tmp_dir.join(format!("track_{audio_stream_index}.wav"));
    let out_prefix = tmp_dir.join(format!("track_{audio_stream_index}_out"));
    let json_path = tmp_dir.join(format!("track_{audio_stream_index}_out.json"));

    // Extract 16 kHz mono WAV with voice-band filter + dynamic loudness leveling so
    // quiet or fast callouts come through clearly without distortion.
    let ffmpeg = find_ffmpeg();
    let wav_out = new_hidden_cmd(&ffmpeg)
        .args([
            "-y",
            "-i",
            &video_path.to_string_lossy(),
            "-map",
            &format!("0:a:{audio_stream_index}"),
            "-af",
            "highpass=f=85,lowpass=f=8000,dynaudnorm=f=150:g=15",
            "-ar",
            "16000",
            "-ac",
            "1",
            "-c:a",
            "pcm_s16le",
            &wav_path.to_string_lossy(),
        ])
        .output()
        .context("failed extracting audio WAV for Whisper")?;
    if !wav_out.status.success() {
        bail!(
            "ffmpeg WAV extraction failed: {}",
            String::from_utf8_lossy(&wav_out.stderr)
        );
    }

    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4)
        .to_string();

    // `-l en -bs 5`: lock English + 5-beam decoding for noticeably better accent & slang accuracy
    // `-ml 1 -sow -oj`: clean word-level JSON offsets
    // `-sns -nth 0.70`: suppress non-speech SFX/music hallucinations
    let w_out = new_hidden_cmd(&cli)
        .current_dir(cli.parent().unwrap_or_else(|| Path::new(".")))
        .args([
            "-m",
            &model.to_string_lossy(),
            "-f",
            &wav_path.to_string_lossy(),
            "-l",
            "en",
            "-t",
            &threads,
            "-bs",
            "5",
            "-ml",
            "1",
            "-sow",
            "-sns",
            "-nth",
            "0.70",
            "--prompt",
            "Yo, mate, bruv, bro, innit, let's go, no way, nice shot, what a save, cracked, clutched, whiffed, clip that, gg.",
            "-oj",
            "-of",
            &out_prefix.to_string_lossy(),
        ])
        .output()
        .context("failed running whisper-cli.exe")?;

    let _ = fs::remove_file(&wav_path);

    if !w_out.status.success() || !json_path.exists() {
        bail!(
            "Whisper transcription failed: {}",
            String::from_utf8_lossy(&w_out.stderr)
        );
    }

    let raw = fs::read_to_string(&json_path)?;
    let _ = fs::remove_file(&json_path);
    let parsed: WhisperJsonOutput = serde_json::from_str(&raw)?;

    let mut words = Vec::new();
    for seg in parsed.transcription {
        let cleaned = seg.text.trim();
        if is_noise_token(cleaned) {
            continue;
        }
        let start_s = (seg.offsets.from.max(0) as f64) / 1000.0;
        let end_s = ((seg.offsets.to.max(seg.offsets.from + 80)) as f64) / 1000.0;

        let parts: Vec<&str> = cleaned
            .split_whitespace()
            .filter(|p| !is_noise_token(p))
            .collect();
        if parts.is_empty() {
            continue;
        }

        let step = (end_s - start_s) / parts.len() as f64;
        for (i, part) in parts.iter().enumerate() {
            let ws = start_s + step * i as f64;
            let we = (ws + step).max(ws + 0.06);
            words.push(SubtitleWord {
                text: (*part).to_string(),
                start_secs: (ws * 1000.0).round() / 1000.0,
                end_secs: (we * 1000.0).round() / 1000.0,
            });
        }
    }

    Ok(words)
}

fn hex_to_ass_bgr(hex: &str) -> String {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = &clean[0..2];
        let g = &clean[2..4];
        let b = &clean[4..6];
        format!("&H00{b}{g}{r}").to_uppercase()
    } else {
        "&H00FFFFFF".to_string()
    }
}

fn fmt_ass_time(secs: f64) -> String {
    let clamped = secs.max(0.0);
    let total_cs = (clamped * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

fn escape_ass_text(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('{', "\\{")
        .replace('}', "\\}")
}

/// Maps a source clip timestamp through ordered kept intervals (after subtracting middle cuts)
/// into the concatenated output timeline before speed scaling.
pub fn remap_interval_through_kept(
    w_start: f64,
    w_end: f64,
    kept_segments: &[(f64, f64)],
) -> Option<(f64, f64)> {
    let mut acc = 0.0f64;
    let mut out_start: Option<f64> = None;
    let mut out_end: Option<f64> = None;
    for &(seg_s, seg_e) in kept_segments {
        let seg_len = (seg_e - seg_s).max(0.0);
        if w_end > seg_s && w_start < seg_e {
            let cs = w_start.max(seg_s) - seg_s + acc;
            let ce = w_end.min(seg_e) - seg_s + acc;
            if ce - cs > 0.01 {
                out_start = Some(out_start.map_or(cs, |prev| prev.min(cs)));
                out_end = Some(out_end.map_or(ce, |prev| prev.max(ce)));
            }
        }
        acc += seg_len;
    }
    match (out_start, out_end) {
        (Some(s), Some(e)) if e > s => Some((s, e)),
        _ => None,
    }
}

/// Generates a styled CapCut-style ASS (Advanced SubStation Alpha) subtitle file
/// with per-word active color highlight + smooth pop scale animation, synced to
/// the trimmed, cut-adjusted & speed-scaled export timeline.
pub fn write_capcut_ass_file(
    out_path: &Path,
    payload: &SubtitleExportPayload,
    play_res_x: u32,
    play_res_y: u32,
    trim_start: f64,
    trim_end: f64,
    kept_segments: &[(f64, f64)],
    speed: f32,
) -> Result<()> {
    let style = &payload.style;
    let speed = speed.clamp(0.25, 2.0) as f64;
    let per_line = style.words_per_line.clamp(1, 6);
    let fallback_seg = [(trim_start, trim_end)];
    let segments = if kept_segments.is_empty() {
        &fallback_seg[..]
    } else {
        kept_segments
    };

    // Filter & remap word timestamps through kept segments (honoring middle cuts) + speed scale
    let mut mapped: Vec<SubtitleWord> = payload
        .words
        .iter()
        .filter(|w| !w.text.trim().is_empty())
        .filter_map(|w| {
            let (s_raw, e_raw) = remap_interval_through_kept(w.start_secs, w.end_secs, segments)?;
            let s = s_raw.max(0.0) / speed;
            let e = e_raw.max(s_raw + 0.05) / speed;
            Some(SubtitleWord {
                text: if style.uppercase {
                    w.text.to_uppercase()
                } else {
                    w.text.clone()
                },
                start_secs: s,
                end_secs: e.max(s + 0.05),
            })
        })
        .collect();

    if mapped.is_empty() {
        bail!("no subtitles within selected trim range");
    }

    // Group words into crisp short phrases (breaking on >0.5s pauses too)
    let mut phrases: Vec<Vec<SubtitleWord>> = Vec::new();
    let mut cur: Vec<SubtitleWord> = Vec::new();
    for w in mapped.drain(..) {
        let gap = cur
            .last()
            .map(|prev| w.start_secs - prev.end_secs)
            .unwrap_or(0.0);
        if cur.len() >= per_line || (!cur.is_empty() && gap > 0.55) {
            phrases.push(std::mem::take(&mut cur));
        }
        cur.push(w);
    }
    if !cur.is_empty() {
        phrases.push(cur);
    }

    let primary_bgr = hex_to_ass_bgr(&style.text_color);
    let highlight_bgr = hex_to_ass_bgr(&style.highlight_color);
    // Scale proportionally to BOTH width and height so narrow 9:16 (1080x1920) exports never overflow
    let scale_factor = (play_res_x as f32 / 1280.0)
        .min(play_res_y as f32 / 720.0)
        .clamp(0.72, 2.2);
    let scaled_font = ((style.font_size as f32) * scale_factor).round() as u32;
    let margin_lr = ((play_res_x as f32) * 0.06).round().clamp(32.0, 96.0) as u32;

    let (border_style, outline, shadow, back_color) = match style.preset.as_str() {
        "clean_bar" => (3, 10, 0, "&H55000000"),
        "neon_glow" => (1, 5, 3, "&H80000000"),
        _ => (1, 6, 3, "&H80000000"), // capcut_pop
    };

    // Position via Alignment=2 (bottom-center) + MarginV rather than \pos() so libass wraps
    // cleanly within MarginL/MarginR using WrapStyle: 0 on narrow portrait canvases.
    let pos_pct = style.position_y.clamp(10, 90) as f64 / 100.0;
    let margin_v = (((1.0 - pos_pct) * play_res_y as f64) - (scaled_font as f64 * 0.5))
        .round()
        .clamp(24.0, (play_res_y.saturating_sub(scaled_font + 24)) as f64) as u32;

    let mut ass = String::new();
    ass.push_str("[Script Info]\n");
    ass.push_str("ScriptType: v4.00+\n");
    ass.push_str(&format!("PlayResX: {play_res_x}\n"));
    ass.push_str(&format!("PlayResY: {play_res_y}\n"));
    ass.push_str("WrapStyle: 0\nScaledBorderAndShadow: yes\n\n");

    ass.push_str("[V4+ Styles]\n");
    ass.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    ass.push_str(&format!(
        "Style: CapCut,{},{},{},{},&H00000000,{},-1,0,0,0,100,100,0,0,{},{},{},2,{},{},{},1\n\n",
        style.font_family,
        scaled_font,
        primary_bgr,
        highlight_bgr,
        back_color,
        border_style,
        outline,
        shadow,
        margin_lr,
        margin_lr,
        margin_v,
    ));

    ass.push_str("[Events]\n");
    ass.push_str("Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");

    for phrase in phrases {
        for (active_idx, active_word) in phrase.iter().enumerate() {
            let start_t = active_word.start_secs;
            let end_t = phrase
                .get(active_idx + 1)
                .map(|next| next.start_secs.max(active_word.end_secs).min(active_word.end_secs + 0.35))
                .unwrap_or(active_word.end_secs);

            let mut line = String::from("{\\an2}");
            for (i, w) in phrase.iter().enumerate() {
                if i > 0 {
                    line.push(' ');
                }
                let esc = escape_ass_text(&w.text);
                if i == active_idx {
                    if style.preset == "capcut_pop" || style.preset == "neon_glow" {
                        line.push_str(&format!(
                            "{{\\c{highlight_bgr}\\fscx114\\fscy114\\t(0,110,\\fscx100\\fscy100)}}{esc}{{\\r}}"
                        ));
                    } else {
                        line.push_str(&format!("{{\\c{highlight_bgr}}}{esc}{{\\r}}"));
                    }
                } else {
                    line.push_str(&format!("{{\\c{primary_bgr}}}{esc}"));
                }
            }

            ass.push_str(&format!(
                "Dialogue: 0,{},{},CapCut,,0,0,0,,{}\n",
                fmt_ass_time(start_t),
                fmt_ass_time(end_t),
                line
            ));
        }
    }

    fs::write(out_path, ass)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_sha256_verification_accepts_valid_and_rejects_tampered() {
        let p = std::env::temp_dir().join(format!("clippy-sha-test-{}.bin", uuid::Uuid::new_v4()));
        fs::write(&p, b"clippy").expect("write temp file");
        // sha256("clippy")
        let mut hasher = Sha256::new();
        hasher.update(b"clippy");
        let good: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();

        verify_file_sha256(&p, &good).expect("matching sha256 should succeed");
        assert!(
            verify_file_sha256(&p, "0000000000000000000000000000000000000000000000000000000000000000").is_err(),
            "mismatched sha256 must fail"
        );
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn subtitle_remap_subtracts_middle_cuts_and_wraps_portrait() {
        // Kept [2..5] (3s) and [10..15] (5s) -> word at 11..12 should land at 4..5
        let kept = vec![(2.0, 5.0), (10.0, 15.0)];
        assert_eq!(remap_interval_through_kept(6.0, 8.0, &kept), None);
        let (s, e) = remap_interval_through_kept(11.0, 12.0, &kept).expect("mapped");
        assert!((s - 4.0).abs() < 0.001 && (e - 5.0).abs() < 0.001);

        let p = std::env::temp_dir().join(format!("clippy-sub-test-{}.ass", uuid::Uuid::new_v4()));
        let payload = SubtitleExportPayload {
            words: vec![
                SubtitleWord { text: "first".into(), start_secs: 2.5, end_secs: 3.0 },
                SubtitleWord { text: "cutout".into(), start_secs: 6.5, end_secs: 7.0 },
                SubtitleWord { text: "after".into(), start_secs: 11.0, end_secs: 11.5 },
            ],
            style: SubtitleStyle { enabled: true, ..Default::default() },
        };
        write_capcut_ass_file(&p, &payload, 1080, 1920, 2.0, 15.0, &kept, 1.0).expect("write ass");
        let ass = fs::read_to_string(&p).expect("read ass");
        let _ = fs::remove_file(&p);
        assert!(ass.contains("WrapStyle: 0"), "portrait ASS must smart-wrap");
        assert!(!ass.contains("\\pos("), "ASS should not disable wrapping with \\pos");
        assert!(!ass.contains("CUTOUT"), "cut words must be omitted");
        assert!(ass.contains("0:00:04.00"), "post-cut word must shift earlier by cut duration");
    }
}
