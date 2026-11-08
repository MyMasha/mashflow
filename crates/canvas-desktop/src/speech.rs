//! Windows Speech-to-Text engine with real-time streaming hypotheses,
//! manual stop/cancel support, configurable timeouts, and automatic offline SAPI fallback.

#[cfg(windows)]
use std::io::{BufRead, BufReader};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
#[cfg(windows)]
use std::sync::Mutex;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use windows::Foundation::{TimeSpan, TypedEventHandler};
#[cfg(windows)]
use windows::Media::SpeechRecognition::{
    SpeechRecognitionHypothesisGeneratedEventArgs, SpeechRecognitionResultStatus, SpeechRecognizer,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Debug)]
pub enum SpeechUpdate {
    /// Live partial text updated in real-time as the user speaks.
    Partial(String),
    /// Final result when recognition completes or is stopped by the user.
    Finished(Result<String, String>),
}

/// Runs speech recognition on the current thread, streaming live partial updates via `on_update`
/// and stopping cleanly when `cancel` is set to `true` or when the user finishes speaking.
#[cfg(windows)]
pub fn listen_streaming(
    cancel: Arc<AtomicBool>,
    lang: &str,
    on_update: impl Fn(SpeechUpdate) + Send + Sync + 'static,
) {
    let callback = Arc::new(on_update);
    match listen_winrt(&cancel, callback.clone()) {
        Ok(text) => {
            callback(SpeechUpdate::Finished(Ok(text)));
        }
        Err(err) if err == "speech cancelled" => {
            callback(SpeechUpdate::Finished(Err(err)));
        }
        Err(winrt_err) => {
            // Automatic fallback to Windows Offline Desktop SAPI (System.Speech)
            match listen_sapi_fallback(&cancel, lang, callback.clone()) {
                Ok(text) if !text.trim().is_empty() => {
                    callback(SpeechUpdate::Finished(Ok(text)));
                }
                Ok(_) => {
                    callback(SpeechUpdate::Finished(Err(winrt_err)));
                }
                Err(_) => {
                    callback(SpeechUpdate::Finished(Err(winrt_err)));
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn listen_streaming(
    _cancel: Arc<AtomicBool>,
    _lang: &str,
    on_update: impl Fn(SpeechUpdate) + Send + Sync + 'static,
) {
    on_update(SpeechUpdate::Finished(Err(
        "speech recognition requires Windows".into(),
    )));
}

#[cfg(windows)]
fn to_timespan(dur: Duration) -> TimeSpan {
    // 1 TimeSpan tick = 100 nanoseconds
    TimeSpan {
        Duration: (dur.as_nanos() / 100) as i64,
    }
}

#[cfg(windows)]

fn listen_winrt(
    cancel: &Arc<AtomicBool>,
    callback: Arc<dyn Fn(SpeechUpdate) + Send + Sync>,
) -> Result<String, String> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }

    let recognizer =
        SpeechRecognizer::new().map_err(|e| format!("speech recognizer unavailable: {e}"))?;

    // Configure generous timeouts so pauses between words don't cut off dictation prematurely.
    if let Ok(timeouts) = recognizer.Timeouts() {
        let _ = timeouts.SetInitialSilenceTimeout(to_timespan(Duration::from_secs(8)));
        let _ = timeouts.SetEndSilenceTimeout(to_timespan(Duration::from_millis(2200)));
        let _ = timeouts.SetBabbleTimeout(to_timespan(Duration::from_secs(60)));
    }

    // MUST compile constraints before calling RecognizeAsync on WinRT SpeechRecognizer!
    let compile_op = recognizer
        .CompileConstraintsAsync()
        .map_err(|e| format!("cannot compile speech constraints: {e}"))?;
    let compile_res = compile_op
        .join()
        .map_err(|e| format!("speech constraint compilation failed: {e}"))?;
    let compile_status = compile_res.Status().map_err(|e| e.to_string())?;
    if compile_status != SpeechRecognitionResultStatus::Success {
        return Err(format!(
            "speech constraint compilation status: {compile_status:?}"
        ));
    }

    let accumulated = Arc::new(Mutex::new(String::new()));
    let latest_hypothesis = Arc::new(Mutex::new(String::new()));

    let acc_for_cb = accumulated.clone();
    let hyp_for_cb = latest_hypothesis.clone();
    let cb_for_event = callback.clone();

    let token = recognizer
        .HypothesisGenerated(&TypedEventHandler::<
            SpeechRecognizer,
            SpeechRecognitionHypothesisGeneratedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                if let Ok(hyp) = args.Hypothesis() {
                    if let Ok(hstr) = hyp.Text() {
                        let part = hstr.to_string_lossy();
                        let part_trimmed = part.trim();
                        if !part_trimmed.is_empty() {
                            if let Ok(mut h) = hyp_for_cb.lock() {
                                *h = part_trimmed.to_string();
                            }
                            let prefix = acc_for_cb
                                .lock()
                                .map(|a| a.clone())
                                .unwrap_or_default();
                            let combined = if prefix.is_empty() {
                                part_trimmed.to_string()
                            } else {
                                format!("{prefix} {part_trimmed}")
                            };
                            cb_for_event(SpeechUpdate::Partial(combined));
                        }
                    }
                }
            }
            Ok(())
        }))
        .ok();

    // Multi-phrase recognition loop: keeps listening across sentences until the user clicks Stop
    // or stops speaking.
    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(mut h) = latest_hypothesis.lock() {
            h.clear();
        }

        let operation = match recognizer.RecognizeAsync() {
            Ok(op) => op,
            Err(e) => {
                let current = accumulated.lock().map(|a| a.clone()).unwrap_or_default();
                if !current.is_empty() {
                    break;
                }
                return Err(format!("cannot start recognition: {e}"));
            }
        };

        // Wait for recognition on a channel while polling `cancel` every 35ms
        let op_for_wait = operation.clone();
        let (op_tx, op_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = op_tx.send(op_for_wait.join());
        });

        let mut join_res = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = operation.Cancel();
                break;
            }
            match op_rx.recv_timeout(Duration::from_millis(35)) {
                Ok(res) => {
                    join_res = Some(res);
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        if cancel.load(Ordering::Relaxed) {
            let hyp = latest_hypothesis
                .lock()
                .map(|h| h.clone())
                .unwrap_or_default();
            if !hyp.is_empty() {
                if let Ok(mut acc) = accumulated.lock() {
                    if !acc.is_empty() {
                        acc.push(' ');
                    }
                    acc.push_str(&hyp);
                }
            }
            break;
        }

        match join_res {
            Some(Ok(result)) => {
                let status = result
                    .Status()
                    .unwrap_or(SpeechRecognitionResultStatus::Unknown);
                if status == SpeechRecognitionResultStatus::Success {
                    let phrase = result
                        .Text()
                        .map(|t| t.to_string_lossy().trim().to_string())
                        .unwrap_or_default();
                    if !phrase.is_empty() {
                        if let Ok(mut acc) = accumulated.lock() {
                            if !acc.is_empty() {
                                acc.push(' ');
                            }
                            acc.push_str(&phrase);
                            callback(SpeechUpdate::Partial(acc.clone()));
                        }
                        // Continue listening for the next sentence unless user clicks Stop
                        continue;
                    } else {
                        // Silence reached after speaking
                        break;
                    }
                } else if status == SpeechRecognitionResultStatus::UserCanceled {
                    break;
                } else {
                    let current = accumulated.lock().map(|a| a.clone()).unwrap_or_default();
                    if !current.is_empty() {
                        break;
                    }
                    return Err(format!("speech recognition failed ({status:?})"));
                }
            }
            Some(Err(e)) => {
                let current = accumulated.lock().map(|a| a.clone()).unwrap_or_default();
                if !current.is_empty() {
                    break;
                }
                return Err(e.to_string());
            }
            None => break,
        }
    }

    if let Some(tok) = token {
        let _ = recognizer.RemoveHypothesisGenerated(tok);
    }

    let final_text = accumulated
        .lock()
        .map(|a| a.trim().to_string())
        .unwrap_or_default();
    if final_text.is_empty() {
        let hyp = latest_hypothesis
            .lock()
            .map(|h| h.trim().to_string())
            .unwrap_or_default();
        if !hyp.is_empty() {
            return Ok(hyp);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("speech cancelled".into());
        }
        return Err("nothing was recognized".into());
    }
    Ok(final_text)
}

/// Offline SAPI fallback using Windows `System.Speech.Recognition.SpeechRecognitionEngine`
/// when WinRT online speech privacy policy is disabled.
#[cfg(windows)]
fn listen_sapi_fallback(
    cancel: &Arc<AtomicBool>,
    lang: &str,
    callback: Arc<dyn Fn(SpeechUpdate) + Send + Sync>,
) -> Result<String, String> {
    let culture_pref = match lang {
        "fr" => "fr-FR",
        "en" => "en-US",
        _ => "",
    };
    let ps_script = format!(
        r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech
$pref = '{culture_pref}'
$installed = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()
if ($installed.Count -eq 0) {{ exit 2 }}
$chosen = $null
if ($pref -ne '') {{
    $chosen = $installed | Where-Object {{ $_.Culture.Name -like "$pref*" }} | Select-Object -First 1
}}
if (-not $chosen) {{ $chosen = $installed | Select-Object -First 1 }}
$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine($chosen.Culture)
$engine.SetInputToDefaultAudioDevice()
$grammar = New-Object System.Speech.Recognition.DictationGrammar
$engine.LoadGrammar($grammar)
$engine.InitialSilenceTimeout = [TimeSpan]::FromSeconds(8)
$engine.EndSilenceTimeout = [TimeSpan]::FromSeconds(2)
Register-ObjectEvent -InputObject $engine -EventName SpeechHypothesized -Action {{
    $t = $Event.SourceEventArgs.Result.Text
    if ($t) {{ [Console]::WriteLine("PARTIAL:" + $t); [Console]::Out.Flush() }}
}} | Out-Null
$res = $engine.Recognize([TimeSpan]::FromSeconds(25))
if ($res -and $res.Text) {{
    [Console]::WriteLine("FINAL:" + $res.Text)
    [Console]::Out.Flush()
}}
"#
    );

    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;

    let stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
    let latest = Arc::new(Mutex::new(String::new()));
    let latest_reader = latest.clone();
    let cb_reader = callback.clone();

    let reader_handle = std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(part) = line.strip_prefix("PARTIAL:") {
                let trimmed = part.trim().to_string();
                if !trimmed.is_empty() {
                    if let Ok(mut l) = latest_reader.lock() {
                        *l = trimmed.clone();
                    }
                    cb_reader(SpeechUpdate::Partial(trimmed));
                }
            } else if let Some(fin) = line.strip_prefix("FINAL:") {
                let trimmed = fin.trim().to_string();
                if !trimmed.is_empty() {
                    if let Ok(mut l) = latest_reader.lock() {
                        *l = trimmed;
                    }
                }
            }
        }
    });

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => {
                let _ = child.wait();
                break;
            }
        }
    }


    let _ = reader_handle.join();
    let text = latest.lock().map(|s| s.trim().to_string()).unwrap_or_default();
    if text.is_empty() {
        Err("nothing was recognized".into())
    } else {
        Ok(text)
    }
}
