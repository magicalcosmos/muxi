//! Voice dictation through the macOS Speech framework (`SFSpeechRecognizer`).
//!
//! The command surface mirrors the Windows module: one recognition runs at a
//! time. `voice_listen` resolves with the recognised text and `voice_cancel`
//! aborts the pending recognition so the microphone is released as soon as the
//! user stops it.
//!
//! The system prompts for Speech Recognition and Microphone access on the
//! first use. The matching usage descriptions live in `src-tauri/Info.plist`
//! and are required for the prompts to appear at all.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_avf_audio::{
    AVAudioApplication, AVAudioApplicationRecordPermission, AVAudioEngine, AVAudioInputNode,
    AVAudioNodeTapBlock, AVAudioPCMBuffer, AVAudioTime,
};
use objc2_foundation::{NSLocale, NSError};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};

/// Stop waiting when nothing was heard at all.
const INITIAL_SILENCE_SECONDS: u64 = 8;
/// Speech stops this long after the last partial transcription arrives.
const END_SILENCE_MILLIS: u64 = 1_800;

type TapBlock = RcBlock<dyn Fn(NonNull<AVAudioPCMBuffer>, NonNull<AVAudioTime>)>;
type ResultsBlock = RcBlock<dyn Fn(*mut SFSpeechRecognitionResult, *mut NSError)>;

/// The recognition currently listening.
struct Active {
    id: u64,
    engine: Retained<AVAudioEngine>,
    input: Retained<AVAudioInputNode>,
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    /// Kept alive so the tap block stays valid until the tap is removed.
    _tap: TapBlock,
    /// Kept alive for the lifetime of the recognition task.
    _results: ResultsBlock,
}

// SAFETY: the Objective-C handles and blocks are not mutated through the Rust
// side; audio buffers are fed on the audio thread and results arrive on the
// main queue, both coordinated inside the Speech and AVFAudio frameworks. The
// Rust side only calls the teardown methods while holding the `PENDING` lock,
// and those methods are safe to call from any thread.
unsafe impl Send for Active {}
unsafe impl Sync for Active {}

static PENDING: Mutex<Option<Arc<Active>>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

enum Outcome {
    Partial(String),
    Final(String),
    Failed(String),
}

/// Start listening and resolve with what the user said.
#[tauri::command]
pub async fn voice_listen(lang: String) -> Result<String, String> {
    // One recognition at a time: stop whatever is still listening.
    if let Some(active) = PENDING.lock().unwrap().take() {
        teardown(&active);
    }

    authorize_speech().await?;
    authorize_microphone().await?;

    let (active, mut receiver) = start_listening(&lang)?;
    *PENDING.lock().unwrap() = Some(Arc::clone(&active));

    let mut last_partial = String::new();
    let silence = tokio::time::sleep(Duration::from_secs(INITIAL_SILENCE_SECONDS));
    tokio::pin!(silence);

    loop {
        tokio::select! {
            outcome = receiver.recv() => match outcome {
                Some(Outcome::Partial(text)) => {
                    last_partial = text;
                    silence.as_mut().reset(
                        tokio::time::Instant::now() + Duration::from_millis(END_SILENCE_MILLIS),
                    );
                }
                Some(Outcome::Final(text)) => {
                    release(&active);
                    return Ok(text);
                }
                Some(Outcome::Failed(code)) => {
                    if release(&active) {
                        return Err(code);
                    }
                    // `voice_cancel` already tore the session down.
                    return Err("cancelled".into());
                }
                None => {
                    release(&active);
                    return Err("failed:no_result".into());
                }
            },
            () = &mut silence => {
                // Silence after the last partial result, or nothing heard at
                // all: stop the engine and use what we have.
                release(&active);
                return if last_partial.is_empty() {
                    Err("no_speech".into())
                } else {
                    Ok(last_partial)
                };
            }
        }
    }
}

/// Builds the recogniser, audio engine and tap and starts listening. Runs
/// synchronously so the non-`Send` framework objects never live across an
/// await point.
fn start_listening(
    lang: &str,
) -> Result<(Arc<Active>, tokio::sync::mpsc::UnboundedReceiver<Outcome>), String> {
    let recognizer = make_recognizer(lang)?;
    if !unsafe { recognizer.isAvailable() } {
        return Err("unavailable".into());
    }

    let (outcomes, receiver) = tokio::sync::mpsc::unbounded_channel::<Outcome>();
    let results: ResultsBlock = {
        let outcomes = outcomes.clone();
        RcBlock::new(
            move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| unsafe {
                if !error.is_null() {
                    let _ = outcomes.send(Outcome::Failed(classify_error(&*error)));
                    return;
                }
                if !result.is_null() {
                    let result = &*result;
                    let text = result.bestTranscription().formattedString().to_string();
                    if result.isFinal() {
                        let _ = outcomes.send(Outcome::Final(text));
                    } else if !text.is_empty() {
                        let _ = outcomes.send(Outcome::Partial(text));
                    }
                }
            },
        )
    };

    let engine = unsafe { AVAudioEngine::new() };
    let input = unsafe { engine.inputNode() };
    let format = unsafe { input.outputFormatForBus(0) };
    if unsafe { format.sampleRate() } <= 0.0 {
        return Err("no_microphone".into());
    }

    let request = unsafe { SFSpeechAudioBufferRecognitionRequest::new() };
    unsafe {
        request.setShouldReportPartialResults(true);
    }
    let task = unsafe { recognizer.recognitionTaskWithRequest_resultHandler(&request, &results) };

    let tap: TapBlock = {
        let request = request.clone();
        RcBlock::new(
            move |buffer: NonNull<AVAudioPCMBuffer>, _when: NonNull<AVAudioTime>| unsafe {
                request.appendAudioPCMBuffer(buffer.as_ref());
            },
        )
    };
    let tap_pointer: AVAudioNodeTapBlock = NonNull::from(&*tap).as_ptr();
    unsafe {
        input.installTapOnBus_bufferSize_format_block(0, 1024, Some(&format), tap_pointer);
        engine.prepare();
        if let Err(error) = engine.startAndReturnError() {
            input.removeTapOnBus(0);
            request.endAudio();
            task.cancel();
            return Err(classify_error(&error));
        }
    }

    let active = Arc::new(Active {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        engine,
        input,
        request,
        task,
        _tap: tap,
        _results: results,
    });
    Ok((active, receiver))
}

/// Stop listening. Safe to call when nothing is running.
#[tauri::command]
pub fn voice_cancel() {
    if let Some(active) = PENDING.lock().unwrap().take() {
        teardown(&active);
    }
}

/// Takes the session out of `PENDING` and tears it down when it is still the
/// active one. Returns `false` when `voice_cancel` already did that.
fn release(active: &Arc<Active>) -> bool {
    let ours = {
        let mut pending = PENDING.lock().unwrap();
        if pending.as_ref().is_some_and(|current| current.id == active.id) {
            pending.take();
            true
        } else {
            false
        }
    };
    if ours {
        teardown(active);
    }
    ours
}

fn teardown(active: &Active) {
    unsafe {
        active.input.removeTapOnBus(0);
        active.engine.stop();
        active.request.endAudio();
        active.task.cancel();
    }
}

async fn authorize_speech() -> Result<(), String> {
    let status = unsafe { SFSpeechRecognizer::authorizationStatus() };
    if status == SFSpeechRecognizerAuthorizationStatus::Authorized {
        return Ok(());
    }
    if status == SFSpeechRecognizerAuthorizationStatus::Denied
        || status == SFSpeechRecognizerAuthorizationStatus::Restricted
    {
        return Err("mic_denied".into());
    }

    let (sender, receiver) = tokio::sync::oneshot::channel();
    {
        let sender = Mutex::new(Some(sender));
        let handler = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
            if let Some(sender) = sender.lock().unwrap().take() {
                let _ = sender.send(status);
            }
        });
        unsafe { SFSpeechRecognizer::requestAuthorization(&handler) };
    }

    match receiver.await {
        Ok(status) if status == SFSpeechRecognizerAuthorizationStatus::Authorized => Ok(()),
        _ => Err("mic_denied".into()),
    }
}

async fn authorize_microphone() -> Result<(), String> {
    let permission = unsafe { AVAudioApplication::sharedInstance().recordPermission() };
    if permission == AVAudioApplicationRecordPermission::Granted {
        return Ok(());
    }
    if permission == AVAudioApplicationRecordPermission::Denied {
        return Err("mic_denied".into());
    }

    let (sender, receiver) = tokio::sync::oneshot::channel();
    {
        let sender = Mutex::new(Some(sender));
        let handler = RcBlock::new(move |granted: objc2::runtime::Bool| {
            if let Some(sender) = sender.lock().unwrap().take() {
                let _ = sender.send(granted.as_bool());
            }
        });
        unsafe { AVAudioApplication::requestRecordPermissionWithCompletionHandler(&handler) };
    }

    match receiver.await {
        Ok(true) => Ok(()),
        _ => Err("mic_denied".into()),
    }
}

fn make_recognizer(lang: &str) -> Result<Retained<SFSpeechRecognizer>, String> {
    let locale = pick_locale(lang).ok_or_else(|| "unsupported_language".to_owned())?;
    unsafe { SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale) }
        .ok_or_else(|| "unsupported_language".to_owned())
}

/// Choose one of the locales the speech recogniser actually supports.
fn pick_locale(wanted: &str) -> Option<Retained<NSLocale>> {
    let wanted = wanted.to_ascii_lowercase();
    let candidates: &[&str] = if wanted.starts_with("zh") {
        if wanted.contains("tw") || wanted.contains("hk") || wanted.contains("hant") {
            &["zh-TW", "zh-HK", "zh-CN"]
        } else {
            &["zh-CN", "zh-TW"]
        }
    } else {
        &["en-US", "en-GB"]
    };
    let normalize = |identifier: &str| identifier.replace('_', "-").to_ascii_lowercase();

    let supported: Vec<Retained<NSLocale>> =
        unsafe { SFSpeechRecognizer::supportedLocales() }.iter().collect();
    for candidate in candidates {
        let wanted = normalize(candidate);
        if let Some(found) = supported
            .iter()
            .find(|locale| normalize(&locale.localeIdentifier().to_string()) == wanted)
        {
            return Some(found.clone());
        }
    }
    let primary = candidates
        .first()
        .and_then(|candidate| candidate.split('-').next())
        .unwrap_or("en");
    supported
        .iter()
        .find(|locale| {
            normalize(&locale.localeIdentifier().to_string())
                .split('-')
                .next()
                == Some(primary)
        })
        .cloned()
}

/// Turn an NSError into one of the stable codes the UI maps to a message.
fn classify_error(error: &NSError) -> String {
    match error.code() {
        // kAFAssistantErrorDomain: "Recognition was canceled".
        216 => "cancelled".into(),
        // kAFAssistantErrorDomain: "No speech detected" / retry.
        1101 | 1110 | 203 => "no_speech".into(),
        // kAFAssistantErrorDomain: recogniser failed to initialize.
        1107 => "unavailable".into(),
        code => format!("failed:{}:{code}", error.domain()),
    }
}
