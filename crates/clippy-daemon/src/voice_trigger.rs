use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// Sanitizes the user's wake phrase to safe ASCII letters, digits, and single spaces.
pub fn sanitize_voice_phrase(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '\'' || c.is_whitespace() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        "clippy clip that".to_string()
    } else {
        collapsed.chars().take(48).collect()
    }
}

fn normalize_words(text: &str) -> Vec<String> {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(String::from)
        .collect()
}

fn edit_distance_le_one(a: &str, b: &str) -> bool {
    let ab: Vec<char> = a.chars().collect();
    let bb: Vec<char> = b.chars().collect();
    let (la, lb) = (ab.len(), bb.len());
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while i < la && j < lb {
        if ab[i] == bb[j] {
            i += 1;
            j += 1;
        } else {
            edits += 1;
            if edits > 1 {
                return false;
            }
            if la > lb {
                i += 1;
            } else if lb > la {
                j += 1;
            } else {
                i += 1;
                j += 1;
            }
        }
    }
    if i < la || j < lb {
        edits += 1;
    }
    edits <= 1
}

fn words_match_wake_token(spoken: &str, target: &str) -> bool {
    if spoken == target {
        return true;
    }
    // Common Whisper spellings for Clippy's brand name
    if target == "clippy"
        && matches!(
            spoken,
            "clippie" | "clipi" | "clippe" | "klippy" | "klippie" | "clipy" | "clipper"
        )
    {
        return true;
    }
    // Safe English inflections on action verbs (e.g. "clip" <-> "clipped", "save" <-> "saved")
    if target == "clip" && matches!(spoken, "clipped" | "clips" | "clipping") {
        return true;
    }
    if target == "save" && matches!(spoken, "saved" | "saves" | "saving") {
        return true;
    }
    // Single-character typo tolerance for longer words (e.g. names >= 5 chars)
    if target.len() >= 5 && spoken.len() >= 5 && edit_distance_le_one(spoken, target) {
        return true;
    }
    false
}

/// Checks whether a local Whisper transcript actually contains the configured wake phrase
/// in contiguous word order (rejecting partial suffix matches like "clip that" when the
/// user configured "leo clip that" or "clippy clip that").
pub fn whisper_transcript_matches_phrase(transcript: &str, phrase: &str) -> bool {
    // Strip bracketed/parenthesized Whisper non-speech tags like [BLANK_AUDIO] or (music)
    let mut cleaned = String::with_capacity(transcript.len());
    let mut depth = 0usize;
    for ch in transcript.chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => cleaned.push(ch),
            _ => {}
        }
    }

    let spoken = normalize_words(&cleaned);
    let target = normalize_words(phrase);
    if target.is_empty() || spoken.len() < target.len() {
        return false;
    }

    // Also allow Whisper occasionally splitting a single word like "clip py" -> "clippy"
    if target.len() >= 2 && target[0] == "clippy" {
        let mut merged = Vec::with_capacity(spoken.len());
        let mut idx = 0;
        while idx < spoken.len() {
            if idx + 1 < spoken.len()
                && spoken[idx] == "clip"
                && matches!(spoken[idx + 1].as_str(), "py" | "pee" | "p" | "e" | "y")
            {
                merged.push("clippy".to_string());
                idx += 2;
            } else {
                merged.push(spoken[idx].clone());
                idx += 1;
            }
        }
        if merged.len() >= target.len() {
            for win in merged.windows(target.len()) {
                if win
                    .iter()
                    .zip(target.iter())
                    .all(|(s, t)| words_match_wake_token(s, t))
                {
                    return true;
                }
            }
        }
    }

    for win in spoken.windows(target.len()) {
        if win
            .iter()
            .zip(target.iter())
            .all(|(s, t)| words_match_wake_token(s, t))
        {
            return true;
        }
    }
    false
}

#[cfg(windows)]
fn verify_candidate_with_whisper(
    wav_path: &Path,
    whisper_cli: &Path,
    whisper_model: &Path,
    phrase: &str,
) -> (bool, String) {
    struct TempCleanup<'a>(&'a Path);
    impl Drop for TempCleanup<'_> {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0);
        }
    }
    let _cleanup = TempCleanup(wav_path);

    if !wav_path.exists() {
        return (false, String::new());
    }

    let mut cmd = Command::new(whisper_cli);
    cmd.args(["-m"])
        .arg(whisper_model)
        .args(["-f"])
        .arg(wav_path)
        .args([
            "-nt",
            "-np",
            "--beam-size",
            "1",
            "--best-of",
            "1",
            "-t",
            "4",
            "-l",
            "en",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            warn!("voice trigger Whisper verification failed to spawn: {e}");
            return (false, String::new());
        }
    };

    // Wait up to 10s for Whisper; kill and reap on timeout so a stuck child never freezes voice clipping.
    let deadline = Instant::now() + Duration::from_secs(10);
    let exited_ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    warn!("voice trigger Whisper verification timed out after 10s — killing");
                    let _ = child.kill();
                    let _ = child.wait();
                    return (false, String::new());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return (false, String::new());
            }
        }
    };

    if !exited_ok {
        return (false, String::new());
    }

    let mut raw_out = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = std::io::Read::read_to_end(&mut stdout, &mut raw_out);
    }

    let transcript = String::from_utf8_lossy(&raw_out)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    let matched = whisper_transcript_matches_phrase(&transcript, phrase);
    (matched, transcript)
}

#[cfg(windows)]
use crate::win_sync::WinEvent;

pub struct VoiceTriggerHandle {
    stop: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    #[cfg(windows)]
    wake_event: Option<Arc<WinEvent>>,
    thread: Option<std::thread::JoinHandle<()>>,
    phrase: String,
}

impl VoiceTriggerHandle {
    pub fn phrase(&self) -> &str {
        &self.phrase
    }

    pub fn set_suspended(&self, suspended: bool) {
        if self.suspended.swap(suspended, Ordering::Relaxed) != suspended {
            self.notify_state_change();
        }
    }

    pub fn notify_state_change(&self) {
        #[cfg(windows)]
        if let Some(ref ev) = self.wake_event {
            ev.signal();
        }
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.notify_state_change();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for VoiceTriggerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.notify_state_change();
    }
}

#[cfg(windows)]
mod native_sapi {
    use super::*;
    use std::collections::HashSet;
    use std::io::Write;
    use uuid::Uuid;
    use windows::Win32::Media::Speech::{
        ISpObjectTokenCategory, ISpRecoContext, ISpRecoGrammar, ISpRecoResult, ISpRecognizer,
        SpInprocRecognizer, SpMMAudioIn, SpObjectTokenCategory, SPAO_RETAIN_AUDIO,
        SPCAT_RECOGNIZERS, SPEI_END_SR_STREAM, SPEI_RECOGNITION, SPEI_RESERVED1, SPEI_RESERVED2,
        SPET_LPARAM_IS_OBJECT, SPET_LPARAM_IS_POINTER, SPET_LPARAM_IS_STRING,
        SPET_LPARAM_IS_TOKEN, SPEVENT, SPGS_DISABLED, SPGS_ENABLED, SPPHRASE, SPRAF_Active,
        SPRAF_TopLevel, SPRECOGNIZERSTATUS, SPRST_ACTIVE, SPRST_INACTIVE, SPRS_ACTIVE,
        SPSTATEHANDLE, SPWT_LEXICAL,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };
    use windows_core::{w, GUID, IUnknown, Interface, PCWSTR};

    const RULE_EXACT: u32 = 1;
    const RULE_WILD_BEFORE: u32 = 2;
    const RULE_WILD_AFTER: u32 = 3;
    const RULE_WILD_BOTH: u32 = 4;
    const RULE_DECOY: u32 = 5;
    const RULE_GARBAGE: u32 = 6;
    const RULE_CHOICES: u32 = 10;

    /// SAPI `SPFEI_FLAGCHECK` required on all event interest masks.
    const SPFEI_FLAGCHECK: u64 =
        (1u64 << SPEI_RESERVED1.0 as u32) | (1u64 << SPEI_RESERVED2.0 as u32);

    /// SAPI `SPRULETRANS_WILDCARD` sentinel handle (`(SPSTATEHANDLE)-1`).
    fn wildcard_handle() -> SPSTATEHANDLE {
        SPSTATEHANDLE((-1isize) as *mut core::ffi::c_void)
    }

    fn terminal_handle() -> SPSTATEHANDLE {
        SPSTATEHANDLE(std::ptr::null_mut())
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn pcwstr_to_string(ptr: PCWSTR) -> String {
        if ptr.0.is_null() {
            return String::new();
        }
        ptr.to_string().unwrap_or_default()
    }

    pub struct ComGuard(bool);

    impl ComGuard {
        pub fn init() -> Self {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            Self(hr.is_ok())
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    pub struct SapiSession {
        pub recognizer: ISpRecognizer,
        pub context: ISpRecoContext,
        pub grammar: ISpRecoGrammar,
        pub lang_id: u16,
    }

    impl Drop for SapiSession {
        fn drop(&mut self) {
            unsafe {
                let _ = self.grammar.SetGrammarState(SPGS_DISABLED);
                let _ = self.recognizer.SetRecoState(SPRST_INACTIVE);
            }
        }
    }

    fn pick_fallback_recognizer() -> Option<windows::Win32::Media::Speech::ISpObjectToken> {
        unsafe {
            let cat: ISpObjectTokenCategory =
                CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL).ok()?;
            cat.SetId(SPCAT_RECOGNIZERS, false).ok()?;

            // Prefer an English recognizer first, then any installed recognizer
            for req in [w!("Language=409"), w!("Language=809"), PCWSTR::null()] {
                if let Ok(en) = cat.EnumTokens(req, PCWSTR::null()) {
                    let mut token = None;
                    let mut fetched = 0u32;
                    if en.Next(1, &mut token, Some(&mut fetched)).is_ok() && fetched == 1 {
                        if let Some(tok) = token {
                            return Some(tok);
                        }
                    }
                }
            }
            None
        }
    }

    fn build_decoy_phrases(phrase: &str) -> Vec<String> {
        let phrase_words: Vec<&str> = phrase.split_whitespace().collect();
        let mut seen = HashSet::<String>::new();
        let mut out = Vec::new();
        let mut add = |candidate: String| {
            let lower = candidate.to_ascii_lowercase();
            if !lower.eq_ignore_ascii_case(phrase) && seen.insert(lower) {
                out.push(candidate);
            }
        };

        if phrase_words.len() >= 2 {
            for i in 1..phrase_words.len() {
                let suffix = phrase_words[i..].join(" ");
                add(suffix.clone());
                add(format!("bro {suffix}"));
                add(format!("yo {suffix}"));
                add(format!("please {suffix}"));
            }
        }
        for common in [
            "clip that",
            "clip it",
            "clipped that",
            "save that",
            "click that",
        ] {
            add(common.to_string());
        }
        out
    }

    fn build_grammar(
        context: &ISpRecoContext,
        lang_id: u16,
        phrase: &str,
        ai_verify: bool,
    ) -> windows_core::Result<ISpRecoGrammar> {
        unsafe {
            let grammar = context.CreateGrammar(1)?;
            grammar.ResetGrammar(lang_id)?;

            let mut choices_state = SPSTATEHANDLE::default();
            grammar.GetRule(w!("choices"), RULE_CHOICES, 0, true, &mut choices_state)?;

            let mut variants = vec![phrase.to_string(), format!("hey {phrase}")];
            if phrase == "clippy clip that" {
                variants.push("clippy clipped that".to_string());
                variants.push("hey clippy clipped that".to_string());
            }
            for v in &variants {
                let wide = to_wide_null(v);
                grammar.AddWordTransition(
                    choices_state,
                    terminal_handle(),
                    PCWSTR(wide.as_ptr()),
                    w!(" "),
                    SPWT_LEXICAL,
                    1.0,
                    std::ptr::null(),
                )?;
            }

            let top_attrs = (SPRAF_TopLevel.0 | SPRAF_Active.0) as u32;

            // 1. Exact phrase
            let mut exact_state = SPSTATEHANDLE::default();
            grammar.GetRule(w!("exact"), RULE_EXACT, top_attrs, true, &mut exact_state)?;
            grammar.AddRuleTransition(
                exact_state,
                terminal_handle(),
                choices_state,
                1.0,
                std::ptr::null(),
            )?;

            // 2. Wildcard before phrase
            let mut before_state = SPSTATEHANDLE::default();
            grammar.GetRule(
                w!("wild_before"),
                RULE_WILD_BEFORE,
                top_attrs,
                true,
                &mut before_state,
            )?;
            let mut before_mid = SPSTATEHANDLE::default();
            grammar.CreateNewState(before_state, &mut before_mid)?;
            grammar.AddRuleTransition(
                before_state,
                before_mid,
                wildcard_handle(),
                0.65,
                std::ptr::null(),
            )?;
            grammar.AddRuleTransition(
                before_mid,
                terminal_handle(),
                choices_state,
                1.0,
                std::ptr::null(),
            )?;

            // 3. Wildcard after phrase
            let mut after_state = SPSTATEHANDLE::default();
            grammar.GetRule(
                w!("wild_after"),
                RULE_WILD_AFTER,
                top_attrs,
                true,
                &mut after_state,
            )?;
            let mut after_mid = SPSTATEHANDLE::default();
            grammar.CreateNewState(after_state, &mut after_mid)?;
            grammar.AddRuleTransition(
                after_state,
                after_mid,
                choices_state,
                0.65,
                std::ptr::null(),
            )?;
            grammar.AddRuleTransition(
                after_mid,
                terminal_handle(),
                wildcard_handle(),
                1.0,
                std::ptr::null(),
            )?;

            // 4. Mid-sentence (wildcard before and after) — only when Stage-2 Whisper verifies
            if ai_verify {
                let mut both_state = SPSTATEHANDLE::default();
                grammar.GetRule(
                    w!("wild_both"),
                    RULE_WILD_BOTH,
                    top_attrs,
                    true,
                    &mut both_state,
                )?;
                let mut mid1 = SPSTATEHANDLE::default();
                let mut mid2 = SPSTATEHANDLE::default();
                grammar.CreateNewState(both_state, &mut mid1)?;
                grammar.CreateNewState(both_state, &mut mid2)?;
                grammar.AddRuleTransition(
                    both_state,
                    mid1,
                    wildcard_handle(),
                    0.55,
                    std::ptr::null(),
                )?;
                grammar.AddRuleTransition(mid1, mid2, choices_state, 1.0, std::ptr::null())?;
                grammar.AddRuleTransition(
                    mid2,
                    terminal_handle(),
                    wildcard_handle(),
                    1.0,
                    std::ptr::null(),
                )?;
            }

            // 5. Competing suffix decoys to absorb partial phrases like "clip that"
            let decoys = build_decoy_phrases(phrase);
            if !decoys.is_empty() {
                let mut decoy_state = SPSTATEHANDLE::default();
                grammar.GetRule(w!("decoy"), RULE_DECOY, top_attrs, true, &mut decoy_state)?;
                for d in &decoys {
                    let wide = to_wide_null(d);
                    grammar.AddWordTransition(
                        decoy_state,
                        terminal_handle(),
                        PCWSTR(wide.as_ptr()),
                        w!(" "),
                        SPWT_LEXICAL,
                        0.9,
                        std::ptr::null(),
                    )?;
                }
            }

            // 6. Catch-all garbage rule to absorb unrelated speech
            let mut garbage_state = SPSTATEHANDLE::default();
            grammar.GetRule(
                w!("garbage"),
                RULE_GARBAGE,
                top_attrs,
                true,
                &mut garbage_state,
            )?;
            grammar.AddRuleTransition(
                garbage_state,
                terminal_handle(),
                wildcard_handle(),
                0.85,
                std::ptr::null(),
            )?;

            grammar.Commit(0)?;
            grammar.SetGrammarState(SPGS_ENABLED)?;
            grammar.SetRuleState(PCWSTR::null(), std::ptr::null_mut(), SPRS_ACTIVE)?;
            Ok(grammar)
        }
    }

    pub fn init_session(
        phrase: &str,
        ai_verify: bool,
        attach_audio: bool,
    ) -> windows_core::Result<SapiSession> {
        unsafe {
            let recognizer: ISpRecognizer =
                CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_ALL)?;

            if recognizer.GetRecognizer().is_err() {
                if let Some(tok) = pick_fallback_recognizer() {
                    let _ = recognizer.SetRecognizer(&tok);
                }
            }

            if attach_audio {
                let audio_in: IUnknown = CoCreateInstance(&SpMMAudioIn, None, CLSCTX_ALL)?;
                recognizer.SetInput(&audio_in, true)?;
            }

            let mut status = SPRECOGNIZERSTATUS::default();
            let lang_id = if recognizer.GetStatus(&mut status).is_ok() && status.cLangIDs > 0 {
                status.aLangID[0]
            } else {
                0x0409
            };

            // Best-effort tuning — ignore if a specific engine doesn't support a property
            let _ = recognizer.SetPropertyNum(
                w!("CFGConfidenceRejectionThreshold"),
                if ai_verify { 30 } else { 45 },
            );
            let _ = recognizer.SetPropertyNum(w!("AdaptationOn"), 0);
            let _ = recognizer.SetPropertyNum(w!("ResponseSpeed"), 450);
            let _ = recognizer.SetPropertyNum(w!("ComplexResponseSpeed"), 600);

            let context = recognizer.CreateRecoContext()?;
            let interest = (1u64 << SPEI_RECOGNITION.0 as u32)
                | (1u64 << SPEI_END_SR_STREAM.0 as u32)
                | SPFEI_FLAGCHECK;
            context.SetInterest(interest, interest)?;

            if ai_verify {
                let _ = context.SetAudioOptions(
                    SPAO_RETAIN_AUDIO,
                    std::ptr::null(),
                    std::ptr::null(),
                );
            }

            context.SetNotifyWin32Event()?;
            let grammar = build_grammar(&context, lang_id, phrase, ai_verify)?;

            if attach_audio {
                recognizer.SetRecoState(SPRST_ACTIVE)?;
            }

            Ok(SapiSession {
                recognizer,
                context,
                grammar,
                lang_id,
            })
        }
    }

    /// Writes the retained audio for a recognition result to a standard PCM WAV file.
    fn write_result_wav(
        result: &ISpRecoResult,
        elem_count: u32,
        temp_dir: &Path,
    ) -> Option<PathBuf> {
        unsafe {
            let stream = result.GetAudio(0, elem_count).ok()?;
            let mut fmt_guid = GUID::zeroed();
            let wfex_ptr = stream
                .GetFormat(std::ptr::addr_of_mut!(fmt_guid) as *const GUID)
                .ok()?;
            if wfex_ptr.is_null() {
                return None;
            }
            let wfex = std::ptr::read_unaligned(wfex_ptr);
            CoTaskMemFree(Some(wfex_ptr as *const core::ffi::c_void));

            // Only emit standard PCM WAV (format tag 1)
            if wfex.wFormatTag != 1 || wfex.nChannels == 0 || wfex.nSamplesPerSec == 0 {
                return None;
            }

            let mut pcm = Vec::with_capacity(64 * 1024);
            let mut chunk = [0u8; 8192];
            const MAX_PCM_BYTES: usize = 2 * 1024 * 1024;
            loop {
                let mut read = 0u32;
                let hr = stream.Read(
                    chunk.as_mut_ptr() as *mut core::ffi::c_void,
                    chunk.len() as u32,
                    Some(&mut read),
                );
                if read == 0 {
                    break;
                }
                let take = (read as usize).min(MAX_PCM_BYTES.saturating_sub(pcm.len()));
                pcm.extend_from_slice(&chunk[..take]);
                if pcm.len() >= MAX_PCM_BYTES || hr.is_err() {
                    break;
                }
            }
            if pcm.is_empty() {
                return None;
            }

            let wav_path = temp_dir.join(format!("clippy-vt-{}.wav", Uuid::new_v4().simple()));
            let mut file = std::fs::File::create(&wav_path).ok()?;
            let data_size = pcm.len() as u32;
            let riff_size = 36u32.saturating_add(data_size);

            let mut header = [0u8; 44];
            header[0..4].copy_from_slice(b"RIFF");
            header[4..8].copy_from_slice(&riff_size.to_le_bytes());
            header[8..12].copy_from_slice(b"WAVE");
            header[12..16].copy_from_slice(b"fmt ");
            header[16..20].copy_from_slice(&16u32.to_le_bytes());
            header[20..22].copy_from_slice(&wfex.wFormatTag.to_le_bytes());
            header[22..24].copy_from_slice(&wfex.nChannels.to_le_bytes());
            header[24..28].copy_from_slice(&wfex.nSamplesPerSec.to_le_bytes());
            header[28..32].copy_from_slice(&wfex.nAvgBytesPerSec.to_le_bytes());
            header[32..34].copy_from_slice(&wfex.nBlockAlign.to_le_bytes());
            header[34..36].copy_from_slice(&wfex.wBitsPerSample.to_le_bytes());
            header[36..40].copy_from_slice(b"data");
            header[40..44].copy_from_slice(&data_size.to_le_bytes());

            file.write_all(&header).ok()?;
            file.write_all(&pcm).ok()?;
            Some(wav_path)
        }
    }

    pub enum SapiMatch {
        Ignored,
        Low(String),
        Trigger(String),
        Candidate { wav_path: PathBuf, meta: String },
    }

    fn evaluate_result(
        result: &ISpRecoResult,
        phrase_words: &[String],
        ai_verify: bool,
        muted: bool,
        temp_dir: &Path,
    ) -> SapiMatch {
        unsafe {
            let Ok(phrase_ptr) = result.GetPhrase() else {
                return SapiMatch::Ignored;
            };
            if phrase_ptr.is_null() {
                return SapiMatch::Ignored;
            }
            struct PhraseGuard(*mut SPPHRASE);
            impl Drop for PhraseGuard {
                fn drop(&mut self) {
                    unsafe { CoTaskMemFree(Some(self.0 as *const core::ffi::c_void)) };
                }
            }
            let _guard = PhraseGuard(phrase_ptr);
            let phrase = &(*phrase_ptr).Base;
            let rule_id = phrase.Rule.ulId;

            if rule_id == RULE_DECOY || rule_id == RULE_GARBAGE {
                return SapiMatch::Ignored;
            }

            let elem_count = phrase.Rule.ulCountOfElements;
            let conf = phrase.Rule.SREngineConfidence as f64;
            let mut wildcard_count = 0usize;
            let mut real_words: Vec<(String, f64)> = Vec::new();
            let mut full_text = Vec::new();

            if elem_count > 0 && !phrase.pElements.is_null() {
                let elems = std::slice::from_raw_parts(phrase.pElements, elem_count as usize);
                for el in elems {
                    let mut text = pcwstr_to_string(el.pszDisplayText);
                    if text.is_empty() {
                        text = pcwstr_to_string(el.pszLexicalForm);
                    }
                    let t = text.trim().to_string();
                    if t.is_empty() {
                        continue;
                    }
                    full_text.push(t.clone());
                    if t == "..." {
                        wildcard_count += 1;
                    } else {
                        real_words.push((t, el.SREngineConfidence as f64));
                    }
                }
            }

            let mut start_idx = 0usize;
            if real_words.len() > phrase_words.len() {
                if let Some((w0, _)) = real_words.first() {
                    if w0.eq_ignore_ascii_case("hey")
                        && phrase_words
                            .first()
                            .is_some_and(|pw| !pw.eq_ignore_ascii_case(w0))
                    {
                        start_idx = 1;
                    }
                }
            }

            let mut first_word_conf = 1.0f64;
            let mut min_word_conf = 1.0f64;
            let mut word_sum = 0.0f64;
            let mut matched_words = 0usize;
            for (_, wc) in real_words.iter().skip(start_idx) {
                if matched_words == 0 {
                    first_word_conf = *wc;
                }
                if *wc < min_word_conf {
                    min_word_conf = *wc;
                }
                word_sum += *wc;
                matched_words += 1;
            }

            let avg_word_conf = if matched_words > 0 {
                word_sum / matched_words as f64
            } else {
                conf
            };

            // Keep spoken words out of disk logs for privacy; log numeric confidence metrics only.
            let meta = format!(
                "{:.2}:avg={:.2}:w0={:.2}:wmin={:.2}:wild={}",
                conf, avg_word_conf, first_word_conf, min_word_conf, wildcard_count
            );

            if muted {
                return SapiMatch::Ignored;
            }

            if ai_verify {
                let stage1_pass = (conf >= 0.42 && avg_word_conf >= 0.36)
                    || (first_word_conf >= 0.55 && avg_word_conf >= 0.32);
                if stage1_pass {
                    if let Some(wav_path) = write_result_wav(result, elem_count, temp_dir) {
                        return SapiMatch::Candidate { wav_path, meta };
                    }
                }
                return SapiMatch::Low(meta);
            }

            let req_conf = if wildcard_count == 0 { 0.76 } else { 0.80 };
            let req_avg = if wildcard_count == 0 { 0.78 } else { 0.80 };
            let req_first = if wildcard_count == 0 { 0.62 } else { 0.66 };
            let req_min = if wildcard_count == 0 { 0.52 } else { 0.55 };

            let words_valid = wildcard_count <= 1
                && if phrase_words.len() < 2 {
                    avg_word_conf >= req_avg
                } else {
                    matched_words >= phrase_words.len()
                        && avg_word_conf >= req_avg
                        && first_word_conf >= req_first
                        && min_word_conf >= req_min
                };

            if conf >= req_conf && words_valid {
                SapiMatch::Trigger(meta)
            } else {
                SapiMatch::Low(meta)
            }
        }
    }

    /// Returns `true` if the SAPI audio stream ended (e.g. mic unplug / sleep-wake) and needs rebuild.
    pub fn poll_events(
        context: &ISpRecoContext,
        phrase_words: &[String],
        ai_verify: bool,
        muted: bool,
        temp_dir: &Path,
        mut on_match: impl FnMut(SapiMatch),
    ) -> bool {
        let mut events = [SPEVENT::default(); 8];
        let mut stream_ended = false;
        loop {
            let mut fetched = 0u32;
            let ok = unsafe {
                context
                    .GetEvents(events.len() as u32, events.as_mut_ptr(), &mut fetched)
                    .is_ok()
            };
            if !ok {
                return true;
            }
            if fetched == 0 {
                break;
            }
            for ev in &events[..fetched as usize] {
                let event_id = (ev._bitfield as u32) & 0xFFFF;
                let lparam_type = ((ev._bitfield as u32) >> 16) & 0xFFFF;
                let lparam = ev.lParam.0;

                if event_id == SPEI_END_SR_STREAM.0 as u32 {
                    stream_ended = true;
                }

                if lparam_type == SPET_LPARAM_IS_OBJECT.0 as u32 && lparam != 0 {
                    if event_id == SPEI_RECOGNITION.0 as u32 {
                        let result = unsafe { ISpRecoResult::from_raw(lparam as *mut _) };
                        let m = evaluate_result(&result, phrase_words, ai_verify, muted, temp_dir);
                        on_match(m);
                    } else {
                        let _drop_obj = unsafe { IUnknown::from_raw(lparam as *mut _) };
                    }
                } else if lparam_type == SPET_LPARAM_IS_TOKEN.0 as u32 && lparam != 0 {
                    let _drop_tok = unsafe { IUnknown::from_raw(lparam as *mut _) };
                } else if (lparam_type == SPET_LPARAM_IS_POINTER.0 as u32
                    || lparam_type == SPET_LPARAM_IS_STRING.0 as u32)
                    && lparam != 0
                {
                    unsafe { CoTaskMemFree(Some(lparam as *const core::ffi::c_void)) };
                }
            }
            if (fetched as usize) < events.len() {
                break;
            }
        }
        stream_ended
    }

    pub fn sweep_stale_temp_wavs(temp_dir: &Path) {
        if let Ok(entries) = std::fs::read_dir(temp_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if s.starts_with("clippy-vt-") && s.ends_with(".wav") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

#[cfg(windows)]
pub fn start_voice_trigger(
    raw_phrase: &str,
    mic_muted: Arc<AtomicBool>,
    on_trigger: impl Fn() + Send + Sync + 'static,
) -> VoiceTriggerHandle {
    use windows::Win32::Media::Speech::{SPRST_ACTIVE, SPRST_INACTIVE};
    use windows::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};

    let phrase = sanitize_voice_phrase(raw_phrase);
    let stop = Arc::new(AtomicBool::new(false));
    let suspended = Arc::new(AtomicBool::new(false));
    let wake_event = WinEvent::new_auto().map(Arc::new);
    let thread_wake_event = wake_event.clone();
    let on_trigger = Arc::new(on_trigger);

    let stop_c = stop.clone();
    let suspended_c = suspended.clone();
    let phrase_c = phrase.clone();

    let thread = std::thread::spawn(move || {
        // Two-stage offline voice trigger (100% native Win32 SAPI COM, zero PowerShell):
        // - Stage 1 (always-on, ~0.1% CPU): Windows SAPI 5 in-proc continuous recognizer
        // - Stage 2 (on-demand ~0.6s, 0% idle CPU): when local Whisper is installed, SAPI
        //   runs in high-recall candidate mode and hands the utterance WAV to whisper-cli.exe
        //   for near-zero false positives.
        // - Fallback (no Whisper installed): tightened standalone SAPI word-confidence gates.
        let _com = native_sapi::ComGuard::init();
        let whisper_pair = clippy_core::subtitles::find_fastest_whisper_pair();
        let ai_verify = whisper_pair.is_some();
        let temp_dir = std::env::temp_dir();
        native_sapi::sweep_stale_temp_wavs(&temp_dir);
        let phrase_words: Vec<String> = phrase_c.split_whitespace().map(String::from).collect();

        let last_fired = Arc::new(parking_lot::Mutex::new(
            Instant::now() - Duration::from_secs(30),
        ));
        let verifying = Arc::new(AtomicBool::new(false));
        const COOLDOWN: Duration = Duration::from_secs(3);
        let mut warned_unavailable = false;

        while !stop_c.load(Ordering::Relaxed) {
            let session = match native_sapi::init_session(&phrase_c, ai_verify, true) {
                Ok(s) => {
                    warned_unavailable = false;
                    s
                }
                Err(e) => {
                    if !warned_unavailable {
                        warn!("native Windows Speech recognizer unavailable: {e}");
                        warned_unavailable = true;
                    }
                    // Back off cleanly without polling wakeups
                    if let Some(ref ev) = thread_wake_event {
                        ev.wait_timeout(5000);
                    } else {
                        for _ in 0..50 {
                            if stop_c.load(Ordering::Relaxed) {
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                    continue;
                }
            };

            let sapi_event = unsafe { session.context.GetNotifyEventHandle() };
            let mut reco_active = true;

            info!(
                "offline voice trigger active (native-sapi:0x{:04x}+{}) for phrase: \"{}\"",
                session.lang_id,
                if ai_verify { "whisper" } else { "sapi" },
                phrase_c
            );

            while !stop_c.load(Ordering::Relaxed) {
                // Pause SAPI's acoustic engine completely while muted or when capture is idle.
                let want_active =
                    !mic_muted.load(Ordering::Relaxed) && !suspended_c.load(Ordering::Relaxed);
                if want_active != reco_active {
                    let target_state = if want_active {
                        SPRST_ACTIVE
                    } else {
                        SPRST_INACTIVE
                    };
                    if unsafe { session.recognizer.SetRecoState(target_state) }.is_ok() {
                        reco_active = want_active;
                    }
                }

                // Pure event-driven wait (0 wakeups/sec while nobody is speaking).
                if let Some(ref ev) = thread_wake_event {
                    if !sapi_event.is_invalid() {
                        let handles = [ev.raw(), sapi_event];
                        unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                    } else {
                        let _ = unsafe { session.context.WaitForNotifyEvent(250) };
                    }
                } else {
                    let _ = unsafe { session.context.WaitForNotifyEvent(250) };
                }
                if stop_c.load(Ordering::Relaxed) {
                    break;
                }

                let stream_ended = native_sapi::poll_events(
                    &session.context,
                    &phrase_words,
                    ai_verify,
                    mic_muted.load(Ordering::Relaxed),
                    &temp_dir,
                    |m| match m {
                        native_sapi::SapiMatch::Ignored => {}
                        native_sapi::SapiMatch::Low(meta) => {
                            tracing::debug!("voice trigger near-miss ({meta})");
                        }
                        native_sapi::SapiMatch::Trigger(meta) => {
                            if mic_muted.load(Ordering::Relaxed) {
                                return;
                            }
                            let mut lf = last_fired.lock();
                            if lf.elapsed() >= COOLDOWN {
                                *lf = Instant::now();
                                drop(lf);
                                info!("voice trigger matched ({meta}) — saving clip");
                                on_trigger();
                            }
                        }
                        native_sapi::SapiMatch::Candidate { wav_path, meta } => {
                            if mic_muted.load(Ordering::Relaxed)
                                || last_fired.lock().elapsed() < COOLDOWN
                            {
                                let _ = std::fs::remove_file(&wav_path);
                                return;
                            }
                            let Some((cli, model)) = whisper_pair.clone() else {
                                let _ = std::fs::remove_file(&wav_path);
                                return;
                            };
                            if verifying
                                .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                                .is_err()
                            {
                                let _ = std::fs::remove_file(&wav_path);
                                return;
                            }

                            let verifying_c = verifying.clone();
                            let last_fired_c = last_fired.clone();
                            let phrase_v = phrase_c.clone();
                            let on_trigger_c = on_trigger.clone();
                            let mic_muted_c = mic_muted.clone();
                            let stop_v = stop_c.clone();

                            std::thread::spawn(move || {
                                struct Guard(Arc<AtomicBool>);
                                impl Drop for Guard {
                                    fn drop(&mut self) {
                                        self.0.store(false, Ordering::Release);
                                    }
                                }
                                let _guard = Guard(verifying_c);

                                let (matched, _transcript) = verify_candidate_with_whisper(
                                    &wav_path, &cli, &model, &phrase_v,
                                );
                                if stop_v.load(Ordering::Relaxed)
                                    || mic_muted_c.load(Ordering::Relaxed)
                                {
                                    return;
                                }
                                if matched {
                                    let mut lf = last_fired_c.lock();
                                    if lf.elapsed() >= COOLDOWN {
                                        *lf = Instant::now();
                                        drop(lf);
                                        info!(
                                            "voice trigger verified by Whisper (sapi={meta}) — saving clip"
                                        );
                                        on_trigger_c();
                                    }
                                } else {
                                    tracing::debug!(
                                        "voice trigger rejected by Whisper (sapi={meta})"
                                    );
                                }
                            });
                        }
                    },
                );
                if stream_ended {
                    info!("Windows Speech audio stream ended — reinitializing voice trigger");
                    break;
                }
            }
            drop(session);
        }
    });

    VoiceTriggerHandle {
        stop,
        suspended,
        wake_event,
        thread: Some(thread),
        phrase,
    }
}

#[cfg(not(windows))]
pub fn start_voice_trigger(
    raw_phrase: &str,
    _mic_muted: Arc<AtomicBool>,
    _on_trigger: impl Fn() + Send + Sync + 'static,
) -> VoiceTriggerHandle {
    VoiceTriggerHandle {
        stop: Arc::new(AtomicBool::new(true)),
        suspended: Arc::new(AtomicBool::new(false)),
        thread: None,
        phrase: sanitize_voice_phrase(raw_phrase),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_voice_phrase_safely() {
        assert_eq!(
            sanitize_voice_phrase("Clippy, clip that!"),
            "clippy clip that"
        );
        assert_eq!(sanitize_voice_phrase("   "), "clippy clip that");
        assert_eq!(
            sanitize_voice_phrase("clip that; $(whoami)"),
            "clip that whoami"
        );
    }

    #[test]
    fn whisper_phrase_verifier_accepts_real_and_rejects_false_positives() {
        assert!(whisper_transcript_matches_phrase(
            "Clippy, clip that!",
            "clippy clip that"
        ));
        assert!(whisper_transcript_matches_phrase(
            "Yo clippy clipped that right now",
            "clippy clip that"
        ));
        assert!(whisper_transcript_matches_phrase(
            "Hey Clippie clip that.",
            "clippy clip that"
        ));
        assert!(whisper_transcript_matches_phrase(
            "clip py clip that",
            "clippy clip that"
        ));
        assert!(whisper_transcript_matches_phrase(
            "Leo, clip that!",
            "leo clip that"
        ));

        assert!(!whisper_transcript_matches_phrase(
            "Clip that.",
            "leo clip that"
        ));
        assert!(!whisper_transcript_matches_phrase(
            "Clip that.",
            "clippy clip that"
        ));
        assert!(!whisper_transcript_matches_phrase(
            "Literally skip that bro",
            "clippy clip that"
        ));
        assert!(!whisper_transcript_matches_phrase(
            "[BLANK_AUDIO] you",
            "clippy clip that"
        ));
        assert!(!whisper_transcript_matches_phrase(
            "clippy said something else then clip that",
            "clippy clip that"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn native_sapi_engine_initializes_and_compiles_grammar() {
        let _com = native_sapi::ComGuard::init();
        let session = native_sapi::init_session("clippy clip that", true, false)
            .expect("Windows SAPI 5 recognizer should initialize and compile grammar cleanly");
        assert_ne!(session.lang_id, 0);
        drop(session);
    }
}
