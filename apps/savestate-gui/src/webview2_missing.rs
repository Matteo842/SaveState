//! Windows without the `WebView2` runtime (some Windows 10 and stripped
//! down systems): no window can be drawn, and a release build has no
//! console. Without this message SaveState would end in silence.

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

/// Microsoft's page of the runtime ("Evergreen", a small installer).
const DOWNLOAD_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

/// True when no window can be made on this computer (written to the log).
pub fn is_missing() -> bool {
    match tauri::webview_version() {
        Ok(version) => {
            tracing::info!("WebView2 {version}");
            false
        }
        Err(error) => {
            tracing::error!("WebView2 is not installed, no window can be opened: {error}");
            true
        }
    }
}

/// Says what is missing and offers Microsoft's page. In English: the
/// translations are in the page, which cannot be drawn.
pub fn tell() {
    let answer = MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title("SaveState")
        .set_description(
            "SaveState needs Microsoft Edge WebView2, a free part of Windows \
             that is missing on this computer.\n\n\
             Open the Microsoft page to download it? Choose \"Evergreen \
             Bootstrapper\", install it, then start SaveState again.",
        )
        .set_buttons(MessageButtons::YesNo)
        .show();
    if answer == MessageDialogResult::Yes
        && let Err(error) = open::that_detached(DOWNLOAD_PAGE)
    {
        tracing::error!("The browser did not open: {error}");
    }
}
