//! Voice dictation through the Windows speech recogniser.
//!
//! The WebView ships without access to the browser speech service, so the Web
//! Speech API always fails inside the app. The composer asks the backend to
//! run `Windows.Media.SpeechRecognition` instead — the same on-device engine
//! behind Win+H — which needs no network and works offline.
//!
//! One recognition runs at a time. `voice_listen` resolves with the recognised
//! text (empty when nothing was heard) and `voice_cancel` aborts the pending
//! recognition so the microphone is released as soon as the user stops it.

use std::sync::Mutex;
use std::time::Duration;

use windows::Foundation::TimeSpan;
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::{
    SpeechRecognitionResult, SpeechRecognitionResultStatus, SpeechRecognizer,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{HRESULT, Interface};
use windows_future::IAsyncOperation;

/// The recognition currently waiting for the user to finish speaking.
static PENDING: Mutex<Option<IAsyncOperation<SpeechRecognitionResult>>> = Mutex::new(None);

/// One millisecond expressed in 100 ns ticks, the unit WinRT timeouts use.
const MS: i64 = 10_000;

/// Stop waiting if the engine never reports back; the recogniser's own
/// timeouts are shorter, this only guards against a wedged speech service.
const MAX_WAIT_SECONDS: u64 = 30;

/// Start listening and resolve with what the user said.
#[tauri::command]
pub async fn voice_listen(lang: String) -> Result<String, String> {
    // WinRT requires every call to happen on a thread that joined an
    // apartment. Async command futures can resume on a different tokio worker
    // after each await, so the whole recognition runs on one blocking thread
    // and waits for the engine with `join()`.
    let listen = tokio::task::spawn_blocking(move || recognize(&lang));
    match tokio::time::timeout(Duration::from_secs(MAX_WAIT_SECONDS), listen).await {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => Err(format!("failed:task:{error}")),
        Err(_) => {
            cancel();
            Err("no_speech".into())
        }
    }
}

/// Stop listening. Safe to call when nothing is running.
#[tauri::command]
pub fn voice_cancel() {
    cancel();
}

fn cancel() {
    if let Some(operation) = PENDING.lock().unwrap().take() {
        // `Cancel` is a WinRT call too, and the command's own thread (the UI
        // thread) has not joined an apartment, so hand it to a fresh thread.
        std::thread::spawn(move || {
            init_apartment();
            let _ = operation.Cancel();
        });
    }
}

/// Join the multithreaded apartment on the current thread. The command may
/// run on any runtime thread; `RPC_E_CHANGED_MODE` means it already belongs
/// to one, which is just as good.
fn init_apartment() {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
}

fn recognize(wanted: &str) -> Result<String, String> {
    init_apartment();

    let language = pick_language(wanted)?;
    let recognizer = SpeechRecognizer::Create(&language)
        .map_err(|error| classify(error.code(), "unavailable"))?;

    if let Ok(timeouts) = recognizer.Timeouts() {
        let span = |ms: i64| TimeSpan { Duration: ms * MS };
        let _ = timeouts.SetInitialSilenceTimeout(span(8_000));
        let _ = timeouts.SetBabbleTimeout(span(10_000));
        let _ = timeouts.SetEndSilenceTimeout(span(1_500));
    }
    if let Ok(ui) = recognizer.UIOptions() {
        // No consent prompt: the app is a desktop program, not a Store app.
        let _ = ui.SetShowConfirmation(false);
    }

    let operation = recognizer
        .RecognizeAsync()
        .map_err(|error| classify(error.code(), "unavailable"))?;
    let identity = operation.as_raw() as usize;
    *PENDING.lock().unwrap() = Some(operation.clone());

    // Block this thread until the engine reports back; `join` sets the
    // completion handler and waits on it, staying on the initialized thread.
    let outcome = operation.join();

    // Only clear the slot if it still holds this operation; a cancel followed
    // by a new listen may already have replaced it. An empty or replaced slot
    // is also the only reliable signal that the failure below was caused by
    // `voice_cancel` rather than the engine refusing to start.
    let cancelled_by_user = {
        let mut pending = PENDING.lock().unwrap();
        let holds_this = pending
            .as_ref()
            .map(|current| current.as_raw() as usize == identity)
            .unwrap_or(false);
        if holds_this {
            pending.take();
        }
        !holds_this
    };
    let _ = recognizer.Close();

    let result = match outcome {
        Ok(result) => result,
        Err(error) if cancelled_by_user => return Err("cancelled".into()),
        Err(error) => return Err(classify(error.code(), "failed")),
    };

    match result.Status() {
        Ok(status) if status == SpeechRecognitionResultStatus::Success => {
            Ok(result.Text().map(|text| text.to_string_lossy()).unwrap_or_default())
        }
        Ok(status) if status == SpeechRecognitionResultStatus::TimeoutExceeded => {
            Err("no_speech".into())
        }
        Ok(status) if status == SpeechRecognitionResultStatus::UserCanceled => {
            Err("cancelled".into())
        }
        Ok(status) if status == SpeechRecognitionResultStatus::MicrophoneUnavailable => {
            Err("no_microphone".into())
        }
        Ok(status) if status == SpeechRecognitionResultStatus::TopicLanguageNotSupported => {
            Err("unsupported_language".into())
        }
        Ok(status) if status == SpeechRecognitionResultStatus::NetworkFailure => {
            Err("failed:network".into())
        }
        Ok(_) => Err("failed:status".into()),
        Err(error) => Err(classify(error.code(), "failed")),
    }
}

/// Choose one of the languages the on-device recogniser actually has.
fn pick_language(wanted: &str) -> Result<Language, String> {
    let requested = if wanted.to_ascii_lowercase().starts_with("zh") {
        "zh-Hans-CN"
    } else {
        "en-US"
    };
    let wanted_primary = requested.split('-').next().unwrap_or_default();

    let supported = SpeechRecognizer::SupportedTopicLanguages()
        .map_err(|error| classify(error.code(), "unsupported_language"))?;
    let count = supported.Size().unwrap_or(0);
    let mut fallback = None;
    for index in 0..count {
        let Ok(language) = supported.GetAt(index) else { continue };
        let tag = language
            .LanguageTag()
            .map(|tag| tag.to_string_lossy())
            .unwrap_or_default();
        if tag.eq_ignore_ascii_case(requested) {
            return Ok(language);
        }
        let same_language = tag
            .split('-')
            .next()
            .map(|primary| primary.eq_ignore_ascii_case(wanted_primary))
            .unwrap_or(false);
        if same_language && fallback.is_none() {
            fallback = Some(language);
        }
    }
    fallback.ok_or_else(|| "unsupported_language".into())
}

/// Turn an HRESULT into one of the stable codes the UI maps to a message.
fn classify(code: HRESULT, fallback: &str) -> String {
    let raw = code.0 as u32;
    match raw {
        // E_ACCESSDENIED: the Windows microphone privacy switch blocks the app.
        0x8007_0005 => "mic_denied".into(),
        // E_ABORT is returned by `Cancel()` on the pending recognition.
        0x8000_4004 => "cancelled".into(),
        // "Privacy statement declined": the Windows speech privacy switch
        // (Settings → Privacy & security → Speech) has never been accepted,
        // so the recogniser refuses to start with this exact HRESULT.
        0x8004_5509 => "speech_consent".into(),
        _ => format!("{fallback}:{raw:#010x}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_denied_is_reported_as_a_microphone_permission_problem() {
        assert_eq!(classify(HRESULT(0x8007_0005_u32 as i32), "unavailable"), "mic_denied");
    }

    #[test]
    fn unknown_failures_keep_their_hresult_for_diagnostics() {
        assert_eq!(classify(HRESULT(0x8000_4005_u32 as i32), "failed"), "failed:0x80004005");
    }

    /// Talks to the real Windows speech service: the microphone is opened for
    /// about a second, so it only runs when asked for explicitly.
    #[test]
    #[ignore = "uses the microphone"]
    fn engine_answers_and_can_be_cancelled() {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let supported = SpeechRecognizer::SupportedTopicLanguages().unwrap();
        let tags: Vec<String> = (0..supported.Size().unwrap())
            .filter_map(|index| supported.GetAt(index).ok())
            .filter_map(|language| language.LanguageTag().ok())
            .map(|tag| tag.to_string_lossy())
            .collect();
        println!("topic languages: {tags:?}");
        assert_eq!(
            pick_language("zh").unwrap().LanguageTag().unwrap().to_string_lossy(),
            "zh-Hans-CN"
        );
        assert!(pick_language("en")
            .unwrap()
            .LanguageTag()
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with("en"));

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let outcome = runtime.block_on(async {
            let listening = tokio::spawn(voice_listen("zh".into()));
            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            voice_cancel();
            listening.await.unwrap()
        });
        println!("cancelled run: {outcome:?}");
        assert!(matches!(outcome, Err(code) if code.starts_with("cancelled")));
    }
}
