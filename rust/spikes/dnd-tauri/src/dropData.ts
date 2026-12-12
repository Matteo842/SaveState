// Reads everything an HTML5 drop delivered. Must run synchronously inside the
// `drop` event: the browser empties the DataTransfer right after.

export interface Html5Drop {
  types: string[];
  /** Text payloads by MIME type, e.g. "text/uri-list" -> "steam://rungameid/..." */
  strings: Record<string, string>;
  files: { name: string; size: number; type: string }[];
  items: {
    kind: string;
    type: string;
    entry: { name: string; isDirectory: boolean; fullPath: string } | null;
  }[];
}

export function readDataTransfer(dt: DataTransfer): { info: Html5Drop; files: File[] } {
  const types = Array.from(dt.types);
  const strings: Record<string, string> = {};
  for (const type of types) {
    if (type !== "Files") {
      strings[type] = dt.getData(type);
    }
  }
  const files = Array.from(dt.files);
  const items = Array.from(dt.items).map((item) => {
    const entry = item.webkitGetAsEntry?.() ?? null;
    return {
      kind: item.kind,
      type: item.type,
      entry: entry
        ? { name: entry.name, isDirectory: entry.isDirectory, fullPath: entry.fullPath }
        : null,
    };
  });
  return {
    info: {
      types,
      strings,
      files: files.map((f) => ({ name: f.name, size: f.size, type: f.type })),
      items,
    },
    files,
  };
}

/** WebView2 only (Windows): sends the File objects to Rust, which reads their real paths. */
export function sendFilesToWebView2(dropId: string, files: File[]): boolean {
  const webview = window.chrome?.webview;
  if (!webview?.postMessageWithAdditionalObjects || files.length === 0) {
    return false;
  }
  webview.postMessageWithAdditionalObjects(`savestate-drop:${dropId}`, files);
  return true;
}
