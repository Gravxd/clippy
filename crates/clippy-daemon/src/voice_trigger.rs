use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
    // Always remove the temp WAV when verification finishes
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

    let output = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            warn!("voice trigger Whisper verification failed to spawn: {e}");
            return (false, String::new());
        }
    };

    if !output.status.success() {
        return (false, String::new());
    }

    let transcript = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    let matched = whisper_transcript_matches_phrase(&transcript, phrase);
    (matched, transcript)
}

pub struct VoiceTriggerHandle {
    stop: Arc<AtomicBool>,
    child: Arc<parking_lot::Mutex<Option<Child>>>,
    thread: Option<std::thread::JoinHandle<()>>,
    phrase: String,
}

impl VoiceTriggerHandle {
    pub fn phrase(&self) -> &str {
        &self.phrase
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut child) = self.child.lock().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for VoiceTriggerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut child) = self.child.lock().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(windows)]
pub fn start_voice_trigger(
    raw_phrase: &str,
    mic_muted: Arc<AtomicBool>,
    on_trigger: impl Fn() + Send + Sync + 'static,
) -> VoiceTriggerHandle {
    let phrase = sanitize_voice_phrase(raw_phrase);
    let stop = Arc::new(AtomicBool::new(false));
    let child_slot: Arc<parking_lot::Mutex<Option<Child>>> = Arc::new(parking_lot::Mutex::new(None));
    let on_trigger = Arc::new(on_trigger);

    let stop_c = stop.clone();
    let child_c = child_slot.clone();
    let phrase_c = phrase.clone();

    let thread = std::thread::spawn(move || {
        // Two-stage offline voice trigger:
        // - Stage 1 (always-on, ~0.1% CPU): Windows SAPI 5 continuous recognizer
        // - Stage 2 (on-demand ~0.6s, 0% idle CPU): when local Whisper is installed, SAPI
        //   runs in high-recall candidate mode (catching fast/casual/mid-sentence speech) and
        //   hands the exact utterance WAV to whisper-cli.exe for near-zero false positives.
        // - Fallback (no Whisper installed): tightened standalone SAPI word-confidence gates.
        let parent_pid = std::process::id();
        let cs_phrase = phrase_c.replace('\\', "").replace('"', "");
        let whisper_pair = clippy_core::subtitles::find_fastest_whisper_pair();
        let ai_verify = if whisper_pair.is_some() { 1 } else { 0 };
        let temp_dir_cs = std::env::temp_dir()
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "");

        let script = format!(
            r#"
$ErrorActionPreference = 'Stop'
$code = @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Speech.Recognition;
using System.Threading;

public class ClippyVoiceListener {{
    private static SpeechRecognitionEngine CreateEngine() {{
        try {{
            return new SpeechRecognitionEngine();
        }} catch {{
            var installed = SpeechRecognitionEngine.InstalledRecognizers();
            RecognizerInfo pick = null;
            foreach (var r in installed) {{
                if (r.Culture.TwoLetterISOLanguageName.Equals("en", StringComparison.OrdinalIgnoreCase)) {{
                    pick = r;
                    break;
                }}
            }}
            if (pick == null && installed.Count > 0) pick = installed[0];
            if (pick == null) throw new InvalidOperationException("No Windows Speech recognizer installed");
            return new SpeechRecognitionEngine(pick);
        }}
    }}

    public static void Run(int parentPid, string phrase, int aiVerify, string tempDir) {{
        var exitEvent = new ManualResetEventSlim(false);
        var watcher = new Thread(() => {{
            try {{
                var p = Process.GetProcessById(parentPid);
                p.WaitForExit();
            }} catch {{}}
            exitEvent.Set();
        }});
        watcher.IsBackground = true;
        watcher.Start();

        var phraseWords = phrase.Split(new[] {{ ' ' }}, StringSplitOptions.RemoveEmptyEntries);

        using (var rec = CreateEngine()) {{
            rec.SetInputToDefaultAudioDevice();
            rec.InitialSilenceTimeout = TimeSpan.Zero;
            rec.BabbleTimeout = TimeSpan.Zero;
            rec.EndSilenceTimeout = TimeSpan.FromMilliseconds(450);
            rec.EndSilenceTimeoutAmbiguous = TimeSpan.FromMilliseconds(600);
            try {{ rec.UpdateRecognizerSetting("CFGConfidenceRejectionThreshold", aiVerify == 1 ? 30 : 45); }} catch {{}}
            try {{ rec.UpdateRecognizerSetting("AdaptationOn", 0); }} catch {{}}

            var choices = new Choices();
            choices.Add(phrase);
            choices.Add("hey " + phrase);
            if (phrase == "clippy clip that") {{
                choices.Add("clippy clipped that");
                choices.Add("hey clippy clipped that");
            }}

            var gbExact = new GrammarBuilder();
            gbExact.Append(choices);
            rec.LoadGrammar(new Grammar(gbExact) {{ Name = "exact", Weight = 1.0f }});

            var gbBefore = new GrammarBuilder();
            gbBefore.AppendWildcard();
            gbBefore.Append(choices);
            rec.LoadGrammar(new Grammar(gbBefore) {{ Name = "wild_before", Weight = 0.65f }});

            var gbAfter = new GrammarBuilder();
            gbAfter.Append(choices);
            gbAfter.AppendWildcard();
            rec.LoadGrammar(new Grammar(gbAfter) {{ Name = "wild_after", Weight = 0.65f }});

            if (aiVerify == 1) {{
                // Mid-sentence triggers are safe when Stage-2 Whisper verifies the exact audio
                var gbBoth = new GrammarBuilder();
                gbBoth.AppendWildcard();
                gbBoth.Append(choices);
                gbBoth.AppendWildcard();
                rec.LoadGrammar(new Grammar(gbBoth) {{ Name = "wild_both", Weight = 0.55f }});
            }}

            // Competing suffix decoys prevent "clip that" alone from triggering multi-word wake phrases
            var decoySet = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            if (phraseWords.Length >= 2) {{
                for (int i = 1; i < phraseWords.Length; i++) {{
                    string suffix = string.Join(" ", phraseWords, i, phraseWords.Length - i);
                    if (!suffix.Equals(phrase, StringComparison.OrdinalIgnoreCase)) {{
                        decoySet.Add(suffix);
                        decoySet.Add("bro " + suffix);
                        decoySet.Add("yo " + suffix);
                        decoySet.Add("please " + suffix);
                    }}
                }}
            }}
            string[] commonDecoys = new[] {{
                "clip that", "clip it", "clipped that", "save that", "click that"
            }};
            foreach (var d in commonDecoys) {{
                if (!d.Equals(phrase, StringComparison.OrdinalIgnoreCase)) {{
                    decoySet.Add(d);
                }}
            }}
            if (decoySet.Count > 0) {{
                var decoyChoices = new Choices();
                foreach (var d in decoySet) decoyChoices.Add(d);
                var gbDecoy = new GrammarBuilder();
                gbDecoy.Append(decoyChoices);
                rec.LoadGrammar(new Grammar(gbDecoy) {{ Name = "decoy", Weight = 0.9f }});
            }}

            var gbGarbage = new GrammarBuilder();
            gbGarbage.AppendWildcard();
            rec.LoadGrammar(new Grammar(gbGarbage) {{ Name = "garbage", Weight = 0.85f }});

            rec.SpeechRecognized += (s, e) => {{
                if (e.Result == null || e.Result.Grammar == null) return;
                string gName = e.Result.Grammar.Name ?? "";
                if (gName == "garbage" || gName == "decoy") {{
                    return;
                }}

                double conf = Math.Round(e.Result.Confidence, 2);
                int wildcardCount = 0;
                double minWordConf = 1.0;
                double firstWordConf = 1.0;
                double wordSum = 0.0;
                int matchedWords = 0;
                if (e.Result.Words != null) {{
                    var realWords = new List<RecognizedWordUnit>();
                    foreach (var wu in e.Result.Words) {{
                        string wt = (wu.Text ?? "").Trim();
                        if (wt == "...") {{
                            wildcardCount++;
                        }} else if (wt.Length > 0) {{
                            realWords.Add(wu);
                        }}
                    }}
                    int startIdx = 0;
                    if (realWords.Count > phraseWords.Length) {{
                        string w0 = (realWords[0].Text ?? "").Trim();
                        if (w0.Equals("hey", StringComparison.OrdinalIgnoreCase)
                            && !phraseWords[0].Equals(w0, StringComparison.OrdinalIgnoreCase)) {{
                            startIdx = 1;
                        }}
                    }}
                    for (int i = startIdx; i < realWords.Count; i++) {{
                        double wc = realWords[i].Confidence;
                        if (matchedWords == 0) firstWordConf = wc;
                        if (wc < minWordConf) minWordConf = wc;
                        wordSum += wc;
                        matchedWords++;
                    }}
                }}

                double avgWordConf = matchedWords > 0 ? (wordSum / matchedWords) : e.Result.Confidence;
                string meta = conf.ToString("0.00", CultureInfo.InvariantCulture)
                    + ":avg=" + Math.Round(avgWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                    + ":w0=" + Math.Round(firstWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                    + ":wmin=" + Math.Round(minWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                    + ":wild=" + wildcardCount
                    + ":" + e.Result.Text;

                if (aiVerify == 1 && e.Result.Audio != null) {{
                    // High-recall Stage-1 gate: let fast/casual speech through to Whisper verification
                    bool stage1Pass = (e.Result.Confidence >= 0.42 && avgWordConf >= 0.36)
                        || (firstWordConf >= 0.55 && avgWordConf >= 0.32);
                    if (stage1Pass) {{
                        try {{
                            string wavPath = Path.Combine(tempDir, "clippy-vt-" + Guid.NewGuid().ToString("N") + ".wav");
                            using (var fs = File.Create(wavPath)) {{
                                e.Result.Audio.WriteToWaveStream(fs);
                            }}
                            Console.Out.WriteLine("CANDIDATE|" + wavPath + "|" + meta);
                            Console.Out.Flush();
                        }} catch {{}}
                    }} else {{
                        Console.Out.WriteLine("LOW:" + meta);
                        Console.Out.Flush();
                    }}
                    return;
                }}

                // Tightened standalone SAPI fallback (when Whisper isn't installed)
                double reqConf = wildcardCount == 0 ? 0.76 : 0.80;
                double reqAvg = wildcardCount == 0 ? 0.78 : 0.80;
                double reqFirst = wildcardCount == 0 ? 0.62 : 0.66;
                double reqMin = wildcardCount == 0 ? 0.52 : 0.55;

                bool wordsValid = wildcardCount <= 1 && (phraseWords.Length < 2
                    ? (avgWordConf >= reqAvg)
                    : (matchedWords >= phraseWords.Length
                        && avgWordConf >= reqAvg
                        && firstWordConf >= reqFirst
                        && minWordConf >= reqMin));

                if (e.Result.Confidence >= reqConf && wordsValid) {{
                    Console.Out.WriteLine("TRIGGER:" + meta);
                    Console.Out.Flush();
                }} else {{
                    Console.Out.WriteLine("LOW:" + meta);
                    Console.Out.Flush();
                }}
            }};

            rec.RecognizeAsync(RecognizeMode.Multiple);
            Console.Out.WriteLine("READY:" + rec.RecognizerInfo.Culture.Name + (aiVerify == 1 ? "+whisper" : "+sapi"));
            Console.Out.Flush();

            exitEvent.Wait();
            try {{ rec.RecognizeAsyncCancel(); }} catch {{}}
        }}
    }}
}}
'@
Add-Type -TypeDefinition $code -ReferencedAssemblies System.Speech
[ClippyVoiceListener]::Run({parent_pid}, "{cs_phrase}", {ai_verify}, "{temp_dir_cs}")
"#
        );

        let last_fired = Arc::new(parking_lot::Mutex::new(
            Instant::now() - Duration::from_secs(30),
        ));
        let verifying = Arc::new(AtomicBool::new(false));
        const COOLDOWN: Duration = Duration::from_secs(3);

        while !stop_c.load(Ordering::Relaxed) {
            let mut cmd = Command::new("powershell.exe");
            cmd.args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    warn!("could not start offline voice trigger: {e}");
                    break;
                }
            };

            let Some(stdout) = child.stdout.take() else {
                let _ = child.kill();
                break;
            };
            if let Some(stderr) = child.stderr.take() {
                std::thread::spawn(move || {
                    let err_reader = BufReader::new(stderr);
                    for line in err_reader.lines().map_while(Result::ok) {
                        let t = line.trim();
                        if !t.is_empty() {
                            warn!("voice trigger stderr: {t}");
                        }
                    }
                });
            }
            *child_c.lock() = Some(child);

            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                if stop_c.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(text) = line else {
                    break;
                };
                let trimmed = text.trim();
                if trimmed == "READY" || trimmed.starts_with("READY:") {
                    info!("offline voice trigger active ({trimmed}) for phrase: \"{phrase_c}\"");
                } else if let Some(rest) = trimmed.strip_prefix("CANDIDATE|") {
                    let mut parts = rest.splitn(2, '|');
                    let wav_str = parts.next().unwrap_or("");
                    let meta = parts.next().unwrap_or("").to_string();
                    let wav_path = PathBuf::from(wav_str);

                    if mic_muted.load(Ordering::Relaxed) {
                        let _ = std::fs::remove_file(&wav_path);
                        continue;
                    }
                    if last_fired.lock().elapsed() < COOLDOWN {
                        let _ = std::fs::remove_file(&wav_path);
                        continue;
                    }
                    let Some((cli, model)) = whisper_pair.clone() else {
                        let _ = std::fs::remove_file(&wav_path);
                        continue;
                    };
                    if verifying
                        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                        .is_err()
                    {
                        let _ = std::fs::remove_file(&wav_path);
                        continue;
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

                        let (matched, transcript) =
                            verify_candidate_with_whisper(&wav_path, &cli, &model, &phrase_v);
                        if stop_v.load(Ordering::Relaxed) || mic_muted_c.load(Ordering::Relaxed) {
                            return;
                        }
                        if matched {
                            let mut lf = last_fired_c.lock();
                            if lf.elapsed() >= COOLDOWN {
                                *lf = Instant::now();
                                drop(lf);
                                info!(
                                    "voice trigger verified by Whisper (\"{transcript}\", sapi={meta}) — saving clip"
                                );
                                on_trigger_c();
                            }
                        } else {
                            info!(
                                "voice trigger rejected by Whisper (\"{transcript}\", sapi={meta})"
                            );
                        }
                    });
                } else if trimmed.starts_with("TRIGGER:") {
                    if mic_muted.load(Ordering::Relaxed) {
                        continue;
                    }
                    let mut lf = last_fired.lock();
                    if lf.elapsed() >= COOLDOWN {
                        *lf = Instant::now();
                        drop(lf);
                        info!("voice trigger matched \"{phrase_c}\" ({trimmed}) — saving clip");
                        on_trigger();
                    }
                } else if trimmed.starts_with("LOW:") {
                    info!("voice trigger near-miss ({trimmed})");
                }
            }

            if let Some(mut c) = child_c.lock().take() {
                let _ = c.kill();
                let _ = c.wait();
            }

            if stop_c.load(Ordering::Relaxed) {
                break;
            }
            for _ in 0..50 {
                if stop_c.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });

    VoiceTriggerHandle {
        stop,
        child: child_slot,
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
        child: Arc::new(parking_lot::Mutex::new(None)),
        thread: None,
        phrase: sanitize_voice_phrase(raw_phrase),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_voice_phrase_safely() {
        assert_eq!(sanitize_voice_phrase("Clippy, clip that!"), "clippy clip that");
        assert_eq!(sanitize_voice_phrase("   "), "clippy clip that");
        assert_eq!(
            sanitize_voice_phrase("clip that; $(whoami)"),
            "clip that whoami"
        );
    }

    #[test]
    fn whisper_phrase_verifier_accepts_real_and_rejects_false_positives() {
        // Real utterances (including mid-sentence, punctuation, and Clippy spellings)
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

        // False positives and partial suffix utterances MUST be rejected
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
}
