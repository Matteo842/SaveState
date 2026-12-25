//! Windows only: the real paths of the files dropped on the window (the
//! "hybrid" drop handler chosen in phase 0, `03-piano-migrazione.md` §7.1).
//!
//! Tauri's own drop handler is off for the main window, so WebView2 gives
//! the page a normal HTML5 drop: `File` objects without their paths, plus
//! the dragged text (a `steam://` link from a browser). The page passes the
//! `File` objects to `chrome.webview.postMessageWithAdditionalObjects`;
//! here WebView2 hands them over as `ICoreWebView2File`, which knows the
//! full path, and the paths go back to the page as `webview2-paths`.
//!
//! This is the only `unsafe` code of the GUI: WebView2 is a COM interface.

#![allow(unsafe_code)]

use serde::Serialize;
use tauri::{Emitter, WebviewWindow};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs,
    ICoreWebView2WebMessageReceivedEventArgs2,
};
use webview2_com::{WebMessageReceivedEventHandler, take_pwstr};
use windows::core::{Interface, PWSTR};

/// Messages from our page that carry dropped files start with this. Every
/// other message (Tauri's own IPC) is left alone.
const MESSAGE_PREFIX: &str = "savestate-drop:";

/// Event name the page listens to (`ui/src/gui_components/DragDropHandler.tsx`).
pub const PATHS_EVENT: &str = "webview2-paths";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DroppedPaths {
    drop_id: String,
    paths: Vec<String>,
    error: Option<String>,
}

/// Adds our message handler to the window's WebView2.
pub fn install(window: &WebviewWindow) -> tauri::Result<()> {
    let target = window.clone();
    window.with_webview(move |webview| {
        // SAFETY: `with_webview` runs this on the main thread, where the
        // WebView2 controller owned by Tauri lives; we only add one more
        // event handler to it.
        let result = unsafe {
            webview.controller().CoreWebView2().and_then(|core| {
                let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        handle_message(&args, &target);
                    }
                    Ok(())
                }));
                let mut token = 0_i64;
                core.add_WebMessageReceived(&handler, &raw mut token)
            })
        };
        if let Err(error) = result {
            tracing::warn!("WebView2 file bridge not installed: {error}");
        }
    })
}

fn handle_message(args: &ICoreWebView2WebMessageReceivedEventArgs, target: &WebviewWindow) {
    let mut raw = PWSTR::null();
    // SAFETY: valid event args from WebView2; the string is freed by
    // `take_pwstr`. A message that is not a plain string makes this call
    // fail: not ours, ignored.
    if unsafe { args.TryGetWebMessageAsString(&raw mut raw) }.is_err() {
        return;
    }
    let message = take_pwstr(raw);
    let Some(drop_id) = message.strip_prefix(MESSAGE_PREFIX) else {
        return;
    };
    let (paths, error) = match read_paths(args) {
        Ok(paths) => (paths, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    let payload = DroppedPaths {
        drop_id: drop_id.to_string(),
        paths,
        error,
    };
    if let Err(error) = target.emit_to(target.label(), PATHS_EVENT, payload) {
        tracing::warn!("cannot send the dropped paths to the page: {error}");
    }
}

fn read_paths(
    args: &ICoreWebView2WebMessageReceivedEventArgs,
) -> windows::core::Result<Vec<String>> {
    let mut paths = Vec::new();
    // SAFETY: COM calls on objects WebView2 gave us for the duration of this
    // event; every returned string is freed by `take_pwstr`.
    unsafe {
        let args2: ICoreWebView2WebMessageReceivedEventArgs2 = args.cast()?;
        let objects = args2.AdditionalObjects()?;
        let mut count = 0_u32;
        objects.Count(&raw mut count)?;
        for index in 0..count {
            let item = objects.GetValueAtIndex(index)?;
            // Dropped files and folders both arrive as `File` objects
            // (phase 0); anything else is skipped.
            if let Ok(file) = item.cast::<ICoreWebView2File>() {
                let mut raw = PWSTR::null();
                file.Path(&raw mut raw)?;
                paths.push(take_pwstr(raw));
            }
        }
    }
    Ok(paths)
}
