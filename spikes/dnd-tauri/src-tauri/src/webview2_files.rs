//! Windows only: real paths of files dropped on the `html5` window.
//!
//! With the native drop handler disabled, WebView2 delivers a normal HTML5 drop:
//! the page sees `File` objects but not their paths. The page passes those objects
//! to `chrome.webview.postMessageWithAdditionalObjects`; here WebView2 hands them
//! over as `ICoreWebView2File` objects, which do know the full path.

use serde::Serialize;
use tauri::{Emitter, WebviewWindow};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2File, ICoreWebView2FileSystemHandle, ICoreWebView2WebMessageReceivedEventArgs,
    ICoreWebView2WebMessageReceivedEventArgs2,
};
use webview2_com::{WebMessageReceivedEventHandler, take_pwstr};
use windows::core::{Interface, PWSTR};

/// Messages from our page that carry dropped files start with this prefix.
/// Every other message (for example Tauri's own IPC) is ignored here.
const MESSAGE_PREFIX: &str = "savestate-drop:";

#[derive(Serialize, Clone)]
struct DroppedPaths {
    drop_id: String,
    paths: Vec<String>,
    error: Option<String>,
}

pub fn install(window: &WebviewWindow) -> tauri::Result<()> {
    let target = window.clone();
    window.with_webview(move |webview| {
        // SAFETY: `with_webview` runs this on the main thread, where the WebView2
        // controller owned by Tauri lives; we only add one more event handler to it.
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
        if let Err(err) = result {
            eprintln!("WebView2 file bridge not installed: {err}");
        }
    })
}

fn handle_message(args: &ICoreWebView2WebMessageReceivedEventArgs, target: &WebviewWindow) {
    let mut raw = PWSTR::null();
    // SAFETY: valid event args from WebView2; the string is freed by take_pwstr.
    // Messages that are not plain strings make this call fail: not ours, ignore them.
    if unsafe { args.TryGetWebMessageAsString(&raw mut raw) }.is_err() {
        return;
    }
    let message = take_pwstr(raw);
    let Some(drop_id) = message.strip_prefix(MESSAGE_PREFIX) else {
        return;
    };
    let payload = match read_paths(args) {
        Ok(paths) => DroppedPaths {
            drop_id: drop_id.to_string(),
            paths,
            error: None,
        },
        Err(err) => DroppedPaths {
            drop_id: drop_id.to_string(),
            paths: Vec::new(),
            error: Some(err.to_string()),
        },
    };
    if let Err(err) = target.emit_to(target.label(), "webview2-paths", payload) {
        eprintln!("cannot send WebView2 paths to the page: {err}");
    }
}

fn read_paths(
    args: &ICoreWebView2WebMessageReceivedEventArgs,
) -> windows::core::Result<Vec<String>> {
    let mut paths = Vec::new();
    // SAFETY: COM calls on objects WebView2 gave us for the duration of this event;
    // every returned string is freed by take_pwstr.
    unsafe {
        let args2: ICoreWebView2WebMessageReceivedEventArgs2 = args.cast()?;
        let objects = args2.AdditionalObjects()?;
        let mut count = 0_u32;
        objects.Count(&raw mut count)?;
        for index in 0..count {
            let item = objects.GetValueAtIndex(index)?;
            let mut raw = PWSTR::null();
            if let Ok(file) = item.cast::<ICoreWebView2File>() {
                file.Path(&raw mut raw)?;
                paths.push(take_pwstr(raw));
            } else if let Ok(handle) = item.cast::<ICoreWebView2FileSystemHandle>() {
                handle.Path(&raw mut raw)?;
                paths.push(format!("{} (FileSystemHandle)", take_pwstr(raw)));
            } else {
                paths.push("<oggetto sconosciuto>".to_string());
            }
        }
    }
    Ok(paths)
}
