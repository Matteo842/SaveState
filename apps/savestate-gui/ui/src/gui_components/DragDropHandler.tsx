// DragDropHandler.tsx — drag and drop on the main window (3.x
// gui_components/drag_drop_handler.py, the overlay of SaveState_gui.py).
//
// The "Drop Here" overlay covers the whole window while something is
// dragged over it (black 78%, white 24 pt bold, 400 ms fade, 08-ui-ux.md
// §14). At the drop it says "Searching..." at once, until SearchOverlay.tsx
// takes its place: a search can end before a fade does. Enter and leave
// events are counted, so moving over child elements does not make it flicker
// (the 3.x problem, 08 §21).

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";
import { insideTauri, type Service } from "../api/service";
import type { DropArgs } from "../api/types";
import { tr } from "../common/i18n";

/** Something we can handle: files, links, text. */
function canDrop(event: DragEvent): boolean {
  const types = Array.from(event.dataTransfer?.types ?? []);
  return types.some((type) => type === "Files" || type === "text/uri-list" || type === "text/plain");
}

interface Props {
  service: Service;
  /** False while a dialog is open or a job runs: drops are refused. */
  enabled: boolean;
  /** Handles one drop. */
  onDrop: (drop: DropArgs) => Promise<void>;
}

export function DragDropOverlay({ service, enabled, onDrop }: Props) {
  const [visible, setVisible] = useState(false);
  // Dropped, and the search is about to start.
  const [dropped, setDropped] = useState(false);
  const live = useRef({ enabled, onDrop, depth: 0, handling: false });
  useEffect(() => {
    live.current.enabled = enabled;
    live.current.onDrop = onDrop;
  });

  useEffect(() => {
    const state = live.current;
    /** `read`: what was dropped. The search has its own overlay from its first moment. */
    const handle = async (read: () => Promise<DropArgs>) => {
      state.handling = true;
      setDropped(true);
      // The keyboard is still in the Explorer: without this, Esc would not
      // reach the search that starts now.
      void service.showWindow().catch(() => {});
      try {
        const drop = await read();
        const done = state.onDrop(drop);
        setDropped(false);
        await done;
      } finally {
        setDropped(false);
        state.handling = false;
      }
    };
    const accept = (event: DragEvent) => state.enabled && !state.handling && canDrop(event);
    const onEnter = (event: DragEvent) => {
      event.preventDefault();
      if (!accept(event)) return;
      state.depth += 1;
      setVisible(true);
    };
    const onOver = (event: DragEvent) => {
      // Always: without it WebView2 opens the dropped file itself.
      event.preventDefault();
      if (event.dataTransfer) event.dataTransfer.dropEffect = accept(event) ? "copy" : "none";
    };
    const onLeave = () => {
      if (state.handling || state.depth === 0) return;
      state.depth -= 1;
      if (state.depth === 0) setVisible(false);
    };
    const onDropEvent = (event: DragEvent) => {
      event.preventDefault();
      const ok = accept(event) && event.dataTransfer;
      state.depth = 0;
      setVisible(false);
      if (!ok || !event.dataTransfer) return;
      // Read everything now: the browser empties the DataTransfer after
      // this event.
      const data = event.dataTransfer;
      const files = Array.from(data.files);
      const uris = data
        .getData("text/uri-list")
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter((line) => line && !line.startsWith("#"));
      const plain = data.getData("text/plain").trim();
      void handle(async () => ({ text: plain || null, paths: await service.droppedPaths(files), uris }));
    };
    document.addEventListener("dragenter", onEnter);
    document.addEventListener("dragover", onOver);
    document.addEventListener("dragleave", onLeave);
    document.addEventListener("drop", onDropEvent);

    // On Linux (WebKit2GTK 4.1), Tauri's native drag-and-drop handler stays
    // enabled so real file paths arrive even when HTML5 DataTransfer is empty.
    // Not in the tests and in the browser preview: there is no Tauri there.
    const unlistenPromise = insideTauri() ? getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "leave" || event.payload.type === "drop") {
        state.depth = 0;
        setVisible(false);
      }
      if (!state.enabled || state.handling) return;
      if (event.payload.type === "enter" || event.payload.type === "over") {
        setVisible(true);
      } else if (event.payload.type === "drop") {
        // Dragged links (steam://...) come in the same list as the files.
        const isLink = (item: string) => /^[a-z][a-z0-9+.-]*:\/\//i.test(item);
        const paths = event.payload.paths.filter((item) => !isLink(item));
        const uris = event.payload.paths.filter(isLink);
        if (paths.length === 0 && uris.length === 0) return;
        void handle(async () => ({ text: null, paths, uris }));
      }
    }).catch(() => () => {}) : null;

    return () => {
      document.removeEventListener("dragenter", onEnter);
      document.removeEventListener("dragover", onOver);
      document.removeEventListener("dragleave", onLeave);
      document.removeEventListener("drop", onDropEvent);
      void unlistenPromise?.then((unlisten) => unlisten());
    };
  }, [service]);

  // Another key: a new element, so "Drop Here" goes without its fade.
  if (dropped) {
    return (
      <div key="dropped" className="drop-overlay visible blocking search-overlay">
        <span className="drop-overlay-text">{tr("Searching...")}</span>
      </div>
    );
  }
  return (
    <div key="over" className={`drop-overlay ${visible ? "visible" : ""}`} aria-hidden={!visible}>
      <span className="drop-overlay-text">{tr("Drop Here")}</span>
    </div>
  );
}
