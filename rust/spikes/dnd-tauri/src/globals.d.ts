// WebView2 adds `window.chrome.webview` on Windows. Only the part we use is declared.
interface WebView2Bridge {
  postMessage(message: unknown): void;
  postMessageWithAdditionalObjects?(message: unknown, objects: ArrayLike<unknown>): void;
}

interface Window {
  chrome?: { webview?: WebView2Bridge };
  /** Toast text, injected by Rust before the toast page loads. */
  __TOAST__?: { title: string; body: string };
}
