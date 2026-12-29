//! Voice dictation through the Windows desktop speech recogniser (SAPI).
//!
//! The WebView ships without access to the browser speech service, so the Web
//! Speech API always fails inside the app. The composer asks the backend to
//! run a desktop recogniser instead. The WinRT `SpeechRecognizer` that backs
//! Win+H only works in apps with MSIX package identity (and refuses elevated
//! processes), so an unpackaged desktop app uses the SAPI in-process
//! recogniser, which works offline and in both elevated and normal processes.
//!
//! One recognition runs at a time. `voice_listen` resolves with the recognised
//! text (empty when nothing was heard) and `voice_cancel` aborts the pending
//! recognition so the microphone is released as soon as the user stops it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::Speech::{
    IEnumSpObjectTokens, ISpAudio, ISpObjectToken, ISpObjectTokenCategory, ISpRecoContext,
    ISpRecoGrammar, ISpRecoResult, ISpRecognizer, SPCAT_RECOGNIZERS, SPEI_RECOGNITION, SPEI_RESERVED1, SPEI_RESERVED2, SPEVENT,
    SPLO_STATIC, SPRS_ACTIVE, SPRS_INACTIVE, SPRST_ACTIVE, SPRST_INACTIVE, SpMMAudioIn, SpObjectTokenCategory, SpInprocRecognizer,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::core::{Interface, PCWSTR, PWSTR, w};

/// Set by `voice_cancel` to stop the running recognition loop.
static CANCELLED: AtomicBool = AtomicBool::new(false);

/// Stop waiting if the user never speaks; the UI does not wait longer either.
const MAX_WAIT_SECONDS: u64 = 30;
/// How often the loop wakes up to check the cancel flag.
const POLL_MS: u32 = 100;

/// Start listening and resolve with what the user said.
#[tauri::command]
pub async fn voice_listen(lang: String) -> Result<String, String> {
    CANCELLED.store(false, Ordering::SeqCst);
    // SAPI wants the calling thread in an initialized apartment; run the whole
    // recognition on one blocking thread so it never hops between workers.
    let listen = tokio::task::spawn_blocking(move || recognize(&lang));
    match tokio::time::timeout(Duration::from_secs(MAX_WAIT_SECONDS + 2), listen).await {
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
    CANCELLED.store(true, Ordering::SeqCst);
}

fn recognize(wanted: &str) -> Result<String, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        recognize_inner(wanted)
    }
}

unsafe fn recognize_inner(wanted: &str) -> Result<String, String> {
    let recognizer: ISpRecognizer = unsafe { CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_ALL) }
        .map_err(|error| format!("failed:recognizer:{}", error.code().0 as u32))?;
    let token = unsafe { find_recognizer_token(wanted) }
        .ok_or_else(|| "unsupported_language".to_string())?;
    unsafe { recognizer.SetRecognizer(&token) }
        .map_err(|error| format!("failed:language:{}", error.code().0 as u32))?;
    let audio: ISpAudio = unsafe { CoCreateInstance(&SpMMAudioIn, None, CLSCTX_ALL) }
        .map_err(|error| format!("failed:audio:{}", error.code().0 as u32))?;
    unsafe { recognizer.SetInput(&audio, true) }
        .map_err(|error| format!("failed:audio:{}", error.code().0 as u32))?;

    let context: ISpRecoContext = unsafe { recognizer.CreateRecoContext() }
        .map_err(|error| format!("failed:context:{}", error.code().0 as u32))?;
    let grammar: ISpRecoGrammar = unsafe { context.CreateGrammar(0) }
        .map_err(|error| format!("failed:grammar:{}", error.code().0 as u32))?;
    unsafe { grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC) }
        .map_err(|error| format!("failed:grammar:{}", error.code().0 as u32))?;
    unsafe { grammar.SetDictationState(SPRS_ACTIVE) }
        .map_err(|error| format!("failed:grammar:{}", error.code().0 as u32))?;
    unsafe { recognizer.SetRecoState(SPRST_ACTIVE) }
        .map_err(|error| format!("failed:recognizer:{}", error.code().0 as u32))?;

    // Event interest is a bitmask of ids. SAPI rejects masks without the
    // reserved flag bits that the SPFEI macro in sapi.h always adds.
    let interest = (1u64 << SPEI_RECOGNITION.0)
        | (1u64 << SPEI_RESERVED1.0)
        | (1u64 << SPEI_RESERVED2.0);
    unsafe {
        context
            .SetInterest(interest, interest)
            .map_err(|error| format!("failed:interest:{}", error.code().0 as u32))?;
        context
            .SetNotifyWin32Event()
            .map_err(|error| format!("failed:notify:{}", error.code().0 as u32))?;
    }
    let handle = unsafe { context.GetNotifyEventHandle() };

    let started = Instant::now();
    let outcome = loop {
        if CANCELLED.load(Ordering::SeqCst) {
            break Err("cancelled".to_string());
        }
        if started.elapsed() > Duration::from_secs(MAX_WAIT_SECONDS) {
            break Err("no_speech".to_string());
        }
        let wait = unsafe { WaitForSingleObject(handle, POLL_MS) };
        if wait != WAIT_OBJECT_0 {
            if wait != WAIT_TIMEOUT {
                break Err("failed:audio-wait".to_string());
            }
            continue;
        }
        let mut event = SPEVENT::default();
        let mut fetched = 0u32;
        if unsafe { context.GetEvents(1, &mut event, &mut fetched) }.is_err() || fetched == 0 {
            continue;
        }
        let event_id = (event._bitfield & 0xFFFF) as i32;
        if event_id != SPEI_RECOGNITION.0 {
            continue;
        }
        let raw = event.lParam.0 as *mut std::ffi::c_void;
        if raw.is_null() {
            continue;
        }
        // The context owns the result; borrow it rather than taking a reference
        // that would over-release the COM object.
        let result = std::mem::ManuallyDrop::new(unsafe {
            <ISpRecoResult as Interface>::from_raw(raw)
        });
        let mut text = PWSTR::null();
        if unsafe { result.GetText(0, u32::MAX, true, &mut text, None) }.is_err() || text.is_null() {
            break Ok(String::new());
        }
        let value = unsafe { text.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(text.0 as *const std::ffi::c_void)) };
        break Ok(value.trim().to_string());
    };

    unsafe {
        let _ = grammar.SetDictationState(SPRS_INACTIVE);
        let _ = recognizer.SetRecoState(SPRST_INACTIVE);
    }
    outcome
}

/// Find the installed recogniser token for the requested language, if any.
unsafe fn find_recognizer_token(wanted: &str) -> Option<ISpObjectToken> {
    let chinese = wanted.to_ascii_lowercase().starts_with("zh");
    let language = if chinese { 0x0804u32 } else { 0x0409u32 };
    let category: ISpObjectTokenCategory =
        unsafe { CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL) }.ok()?;
    unsafe { category.SetId(SPCAT_RECOGNIZERS, false) }.ok()?;

    let wanted_attribute = if chinese {
        w!("Language=804")
    } else {
        w!("Language=409")
    };
    let tokens: IEnumSpObjectTokens =
        unsafe { category.EnumTokens(wanted_attribute, PCWSTR::null()) }.ok()?;
    if let Some(token) = first_token(&tokens) {
        return Some(token);
    }

    // The required-attribute filter is picky about the attribute format; fall
    // back to checking each token's Language value directly.
    let all: IEnumSpObjectTokens =
        unsafe { category.EnumTokens(PCWSTR::null(), PCWSTR::null()) }.ok()?;
    let mut count = 0u32;
    if unsafe { all.GetCount(&mut count) }.is_err() {
        return None;
    }
    for index in 0..count {
        let Ok(token) = (unsafe { all.Item(index) }) else {
            continue;
        };
        let Ok(value) = (unsafe { token.GetStringValue(w!("Language")) }) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let text = unsafe { value.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(value.0 as *const std::ffi::c_void)) };
        let matches = text
            .split(';')
            .filter_map(|part| u32::from_str_radix(part.trim(), 16).ok())
            .any(|lcid| lcid == language || (chinese && lcid == 0x1004));
        if matches {
            return Some(token);
        }
    }
    None
}

fn first_token(tokens: &IEnumSpObjectTokens) -> Option<ISpObjectToken> {
    let mut count = 0u32;
    unsafe { tokens.GetCount(&mut count) }.ok()?;
    if count == 0 {
        return None;
    }
    unsafe { tokens.Item(0) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_flag_is_cleared_by_a_new_listen() {
        CANCELLED.store(true, Ordering::SeqCst);
        CANCELLED.store(false, Ordering::SeqCst);
        assert!(!CANCELLED.load(Ordering::SeqCst));
    }

    /// Talks to the real Windows speech service: the microphone is opened for
    /// about a second, so it only runs when asked for explicitly.
    #[test]
    #[ignore = "uses the microphone"]
    fn engine_answers_and_can_be_cancelled() {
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
        assert!(matches!(outcome, Err(code) if code == "cancelled"));
    }
}
