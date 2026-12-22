// NotePopupWidget.tsx — the note of a profile (3.x
// gui_components/note_popup_widget.py): a see-through preview while the
// mouse is on the note icon, and an editor after a click. A click outside
// saves, Esc cancels.

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { tr } from "../common/i18n";
import { useLayer } from "../controller/layers";
import { Icon } from "./svg_icons";

/** The preview goes away this long after the mouse leaves (3.x). */
export const NOTE_HIDE_DELAY = 350;
const MARGIN = 5;

export interface NoteAnchor {
  id: string;
  name: string;
  text: string;
  /** Where the note icon is (or the row, when it has no note yet). */
  left: number;
  top: number;
  bottom: number;
}

interface Props {
  anchor: NoteAnchor;
  editing: boolean;
  onSave: (text: string) => void;
  onClose: () => void;
}

/** Below the icon, a little to the left; above it when there is no room. */
export function notePlace(
  anchor: Pick<NoteAnchor, "left" | "top" | "bottom">,
  box: { width: number; height: number },
  window: { width: number; height: number },
) {
  const below = anchor.bottom + 4;
  const fits = below + box.height <= window.height - MARGIN;
  return {
    left: Math.max(MARGIN, Math.min(anchor.left - 50, window.width - box.width - MARGIN)),
    top: fits ? below : Math.max(MARGIN, anchor.top - 4 - box.height),
  };
}

export function NotePopupWidget({ anchor, editing, onSave, onClose }: Props) {
  const box = useRef<HTMLDivElement>(null);
  useLayer(box, editing);
  const area = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState(anchor.text);
  const [place, setPlace] = useState({ left: anchor.left, top: anchor.bottom });

  // The editor is a new popup (its key changes), so the size is read once.
  useLayoutEffect(() => {
    if (!box.current) return;
    const { width, height } = box.current.getBoundingClientRect();
    setPlace(notePlace(anchor, { width, height }, { width: window.innerWidth, height: window.innerHeight }));
  }, [anchor]);

  useEffect(() => {
    if (!editing || !area.current) return;
    area.current.focus();
    area.current.setSelectionRange(area.current.value.length, area.current.value.length);
  }, [editing]);

  const save = useCallback(() => {
    if (text.trim() !== anchor.text.trim()) onSave(text);
    onClose();
  }, [text, anchor.text, onSave, onClose]);

  // A press outside saves. On the note icon it does only that: the icon
  // must not open the editor again.
  useEffect(() => {
    if (!editing) return;
    const onDown = (event: MouseEvent) => {
      const target = event.target as HTMLElement;
      if (box.current?.contains(target)) return;
      if (target.closest(`[data-note="${CSS.escape(anchor.id)}"]`)) event.stopPropagation();
      save();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [editing, save, onClose, anchor.id]);

  return (
    <div ref={box} className={`note-popup ${editing ? "editing" : ""}`} style={place} role={editing ? "dialog" : "tooltip"}>
      <div className="note-title">
        <Icon name="note" size={14} />
        <span className="note-name">{anchor.name}</span>
      </div>
      {editing ? (
        <>
          <textarea
            ref={area}
            className="note-text"
            value={text}
            placeholder={tr("Write your note here...")}
            onChange={(event) => setText(event.target.value)}
          />
          <div className="note-buttons">
            <button type="button" className="note-cancel" onClick={onClose}>
              {tr("Cancel")}
            </button>
            <button type="button" className="note-save" onClick={save}>
              {tr("Save")}
            </button>
          </div>
        </>
      ) : (
        <div className="note-text">{anchor.text}</div>
      )}
    </div>
  );
}
