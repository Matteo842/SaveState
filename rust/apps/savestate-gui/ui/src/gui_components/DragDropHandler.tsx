// DragDropHandler.tsx — drag and drop on the main window (3.x
// gui_components/drag_drop_handler.py, the overlay of SaveState_gui.py).
//
// The "Drop Here" overlay covers the whole window while something is
// dragged over it (black 78%, white 24 pt bold, 400 ms fade, 08-ui-ux.md
// §14) and stays with a message while the drop is handled. Enter and leave
// events are counted, so moving over child elements does not make it
// flicker (the 3.x problem, 08 §21).

import { useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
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
  /**
   * Handles one drop. `overlay` changes the overlay text ("Searching...")
   * or hides it (`null`) before a dialog opens, as 3.x does.
   */
  onDrop: (drop: DropArgs, overlay: (text: string | null) => void) => Promise<void>;
}

export function DragDropOverlay({ service, enabled, onDrop }: Props) {
  // The text stays while the overlay fades out.
  const [overlay, setOverlay] = useState({ visible: false, text: "" });
  const live = useRef({ enabled, onDrop, depth: 0, handling: false });
  useEffect(() => {
    live.current.enabled = enabled;
    live.current.onDrop = onDrop;
  });

  useEffect(() => {
    const state = live.current;
    const setText = (text: string | null) =>
      setOverlay((now) => (text === null ? { ...now, visible: false } : { visible: true, text }));
    const accept = (event: DragEvent) => state.enabled && !state.handling && canDrop(event);
    const onEnter = (event: DragEvent) => {
      event.preventDefault();
      if (!accept(event)) return;
      state.depth += 1;
      setText(tr("Drop Here"));
    };
    const onOver = (event: DragEvent) => {
      // Always: without it WebView2 opens the dropped file itself.
      event.preventDefault();
      if (event.dataTransfer) event.dataTransfer.dropEffect = accept(event) ? "copy" : "none";
    };
    const onLeave = () => {
      if (state.handling || state.depth === 0) return;
      state.depth -= 1;
      if (state.depth === 0) setText(null);
    };
    const onDropEvent = (event: DragEvent) => {
      event.preventDefault();
      const ok = accept(event) && event.dataTransfer;
      state.depth = 0;
      if (!ok || !event.dataTransfer) {
        setText(null);
        return;
      }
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
      state.handling = true;
      void (async () => {
        try {
          const paths = await service.droppedPaths(files);
          await state.onDrop({ text: plain || null, paths, uris }, setText);
        } finally {
          state.handling = false;
          setText(null);
        }
      })();
    };
    document.addEventListener("dragenter", onEnter);
    document.addEventListener("dragover", onOver);
    document.addEventListener("dragleave", onLeave);
    document.addEventListener("drop", onDropEvent);
    return () => {
      document.removeEventListener("dragenter", onEnter);
      document.removeEventListener("dragover", onOver);
      document.removeEventListener("dragleave", onLeave);
      document.removeEventListener("drop", onDropEvent);
    };
  }, [service]);

  return (
    <div className={`drop-overlay ${overlay.visible ? "visible" : ""}`} aria-hidden={!overlay.visible}>
      <span className="drop-overlay-text">{overlay.text}</span>
    </div>
  );
}
