use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
    on_trigger: impl Fn() + Send + 'static,
) -> VoiceTriggerHandle {
    let phrase = sanitize_voice_phrase(raw_phrase);
    let stop = Arc::new(AtomicBool::new(false));
    let child_slot: Arc<parking_lot::Mutex<Option<Child>>> = Arc::new(parking_lot::Mutex::new(None));

    let stop_c = stop.clone();
    let child_c = child_slot.clone();
    let phrase_c = phrase.clone();

    let thread = std::thread::spawn(move || {
        // Offline Windows SAPI 5 continuous speech recognizer via inline C# delegate:
        // - Direct native SpeechRecognized callback (zero PowerShell event lag)
        // - Exact + wildcard grammars catch standalone and mid-sentence triggers without
        //   loading the ~66 MB DictationGrammar
        // - Standalone AppendWildcard() garbage sink + exact suffix decoy absorb normal
        //   conversation so SAPI never has to force-align chatter onto the wake phrase
        // - Evaluates real non-wildcard word confidence (ignoring 1.0 wildcard inflation)
        // - Auto-retries if Windows audio devices are still waking from sleep/boot
        // - Watches parent daemon PID so force-closing Clippy never orphans a process
        let parent_pid = std::process::id();
        let cs_phrase = phrase_c.replace('\\', "").replace('"', "");
        let min_conf = if phrase_c.split_whitespace().count() >= 2 {
            "0.55"
        } else {
            "0.68"
        };
        let script = format!(
            r#"
$ErrorActionPreference = 'Stop'
$code = @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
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

    public static void Run(int parentPid, string phrase, double minConf) {{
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
            try {{ rec.UpdateRecognizerSetting("CFGConfidenceRejectionThreshold", 40); }} catch {{}}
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

            var gbWild = new GrammarBuilder();
            gbWild.AppendWildcard();
            gbWild.Append(choices);
            gbWild.AppendWildcard();
            rec.LoadGrammar(new Grammar(gbWild) {{ Name = "wild", Weight = 0.65f }});

            // Competing exact suffix decoy grammar prevents "clip that" or "bro clip that"
            // from triggering multi-word wake phrases like "leo clip that" / "clippy clip that".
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

            // Standalone wildcard garbage sink absorbs everyday Discord/game chatter with
            // zero extra RAM so SAPI never force-aligns normal sentences onto the wake phrase.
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

                // Compute confidence over ONLY the actual wake-phrase words, excluding
                // SAPI's "..." wildcards (which always score 1.0 and otherwise inflate conf).
                // Wildcards on both sides ("... phrase ...") carry the highest false-positive
                // risk during normal conversation, so require progressively tighter scores.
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
                double reqConf = wildcardCount == 0 ? minConf : (wildcardCount == 1 ? Math.Max(minConf, 0.65) : Math.Max(minConf, 0.70));
                double reqAvg = wildcardCount == 0 ? minConf : (wildcardCount == 1 ? 0.68 : 0.74);
                double reqFirst = wildcardCount == 0 ? 0.40 : (wildcardCount == 1 ? 0.50 : 0.55);
                double reqMin = wildcardCount == 0 ? 0.25 : (wildcardCount == 1 ? 0.35 : 0.45);

                bool wordsValid = phraseWords.Length < 2
                    ? (avgWordConf >= reqAvg)
                    : (matchedWords >= phraseWords.Length
                        && avgWordConf >= reqAvg
                        && firstWordConf >= reqFirst
                        && minWordConf >= reqMin);

                if (e.Result.Confidence >= reqConf && wordsValid) {{
                    Console.Out.WriteLine("TRIGGER:" + conf.ToString("0.00", CultureInfo.InvariantCulture)
                        + ":avg=" + Math.Round(avgWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                        + ":w0=" + Math.Round(firstWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                        + ":wmin=" + Math.Round(minWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                        + ":wild=" + wildcardCount
                        + ":" + e.Result.Text);
                    Console.Out.Flush();
                }} else {{
                    Console.Out.WriteLine("LOW:" + conf.ToString("0.00", CultureInfo.InvariantCulture)
                        + ":avg=" + Math.Round(avgWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                        + ":w0=" + Math.Round(firstWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                        + ":wmin=" + Math.Round(minWordConf, 2).ToString("0.00", CultureInfo.InvariantCulture)
                        + ":wild=" + wildcardCount
                        + ":" + e.Result.Text);
                    Console.Out.Flush();
                }}
            }};

            rec.RecognizeAsync(RecognizeMode.Multiple);
            Console.Out.WriteLine("READY:" + rec.RecognizerInfo.Culture.Name);
            Console.Out.Flush();

            exitEvent.Wait();
            try {{ rec.RecognizeAsyncCancel(); }} catch {{}}
        }}
    }}
}}
'@
Add-Type -TypeDefinition $code -ReferencedAssemblies System.Speech
[ClippyVoiceListener]::Run({parent_pid}, "{cs_phrase}", {min_conf})
"#
        );

        let mut last_fired = Instant::now() - Duration::from_secs(30);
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
                } else if trimmed.starts_with("TRIGGER:") {
                    if mic_muted.load(Ordering::Relaxed) {
                        continue;
                    }
                    if last_fired.elapsed() >= COOLDOWN {
                        last_fired = Instant::now();
                        info!("voice trigger matched \"{phrase_c}\" ({trimmed}) — saving clip");
                        on_trigger();
                    }
                } else if trimmed.starts_with("LOW:") {
                    info!("voice trigger near-miss ({trimmed})");
                } else if trimmed.starts_with("DECOY:") {
                    info!("voice trigger ignored decoy ({trimmed})");
                }
            }

            if let Some(mut c) = child_c.lock().take() {
                let _ = c.kill();
                let _ = c.wait();
            }

            if stop_c.load(Ordering::Relaxed) {
                break;
            }
            // Audio device may still be initializing after boot/sleep — retry cleanly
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
    _on_trigger: impl Fn() + Send + 'static,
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
}
