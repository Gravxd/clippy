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
        // - Exact + Wildcard-prefix grammars catch both standalone and mid-sentence triggers
        //   without loading the ~150 MB DictationGrammar
        // - Watches parent daemon PID so force-closing Clippy never orphans a background process
        let parent_pid = std::process::id();
        let cs_phrase = phrase_c.replace('\\', "").replace('"', "");
        let min_conf = if phrase_c.split_whitespace().count() >= 2 {
            "0.46"
        } else {
            "0.58"
        };
        let script = format!(
            r#"
$ErrorActionPreference = 'Stop'
$code = @'
using System;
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

        using (var rec = CreateEngine()) {{
            rec.SetInputToDefaultAudioDevice();
            rec.InitialSilenceTimeout = TimeSpan.Zero;
            rec.BabbleTimeout = TimeSpan.Zero;
            rec.EndSilenceTimeout = TimeSpan.FromMilliseconds(450);
            rec.EndSilenceTimeoutAmbiguous = TimeSpan.FromMilliseconds(600);
            try {{ rec.UpdateRecognizerSetting("CFGConfidenceRejectionThreshold", 30); }} catch {{}}
            try {{ rec.UpdateRecognizerSetting("AdaptationOn", 0); }} catch {{}}

            var choices = new Choices();
            choices.Add(phrase);
            choices.Add("hey " + phrase);
            choices.Add("ok " + phrase);
            if (phrase == "clippy clip that") {{
                choices.Add("clippy clipped that");
                choices.Add("hey clippy clipped that");
                choices.Add("clippy clip it");
                choices.Add("hey clippy clip it");
                choices.Add("clippy click that");
                choices.Add("clippy clip this");
                choices.Add("clippy save that");
            }}

            var gbExact = new GrammarBuilder();
            gbExact.Append(choices);
            rec.LoadGrammar(new Grammar(gbExact) {{ Name = "exact" }});

            var gbBefore = new GrammarBuilder();
            gbBefore.AppendWildcard();
            gbBefore.Append(choices);
            rec.LoadGrammar(new Grammar(gbBefore) {{ Name = "wild_before" }});

            var gbAfter = new GrammarBuilder();
            gbAfter.Append(choices);
            gbAfter.AppendWildcard();
            rec.LoadGrammar(new Grammar(gbAfter) {{ Name = "wild_after" }});

            var gbBoth = new GrammarBuilder();
            gbBoth.AppendWildcard();
            gbBoth.Append(choices);
            gbBoth.AppendWildcard();
            rec.LoadGrammar(new Grammar(gbBoth) {{ Name = "wild_both" }});

            rec.SpeechRecognized += (s, e) => {{
                if (e.Result == null) return;
                double conf = Math.Round(e.Result.Confidence, 2);
                if (e.Result.Confidence >= minConf) {{
                    Console.Out.WriteLine("TRIGGER:" + conf.ToString("0.00", CultureInfo.InvariantCulture) + ":" + e.Result.Text);
                    Console.Out.Flush();
                }} else {{
                    Console.Out.WriteLine("LOW:" + conf.ToString("0.00", CultureInfo.InvariantCulture) + ":" + e.Result.Text);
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
                return;
            }
        };

        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            return;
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
        let mut last_fired = Instant::now() - Duration::from_secs(30);
        const COOLDOWN: Duration = Duration::from_secs(3);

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
            }
        }

        if let Some(mut c) = child_c.lock().take() {
            let _ = c.kill();
            let _ = c.wait();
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
