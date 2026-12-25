// EmptyStateWidget.tsx — in place of the table when there are no profiles
// (gui_components/empty_state_widget.py): the first thing a new user sees.
// It says what can be dropped, and what to do with nothing to drag. The drop
// itself works on the whole window (DragDropHandler.tsx).

import { tr } from "../common/i18n";

/** A gamepad going down into a tray, in the thin lines of the editor drawings. */
function DropPicture() {
  return (
    <svg className="empty-picture" viewBox="0 0 108 84" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M38 6h32c8 0 12 6 14 15 1.5 7-1 13-6 13-4 0-6-3-9-7H39c-3 4-5 7-9 7-5 0-7.5-6-6-13 2-9 6-15 14-15Z" />
      <path d="M40 12v9M35.5 16.5h9" />
      <circle cx="65" cy="19" r="1.5" />
      <circle cx="71" cy="14" r="1.5" />
      <path d="M54 36v20M46 49l8 8 8-8" />
      <path d="M26 52H16v20c0 3 2 5 5 5h66c3 0 5-2 5-5V52H82" />
      <path d="M16 62h20l5 6h26l5-6h20" />
    </svg>
  );
}

export function EmptyStateWidget() {
  const kinds = [tr("Steam link"), tr("Shortcut"), tr("Folder"), tr("Emulator")];
  return (
    <div className="empty-state">
      <div className="empty-box">
        <DropPicture />
        <div className="empty-title">{tr("Drop your first game here")}</div>
        <div className="empty-text">{tr("SaveState looks for its saves by itself.")}</div>
        <div className="empty-kinds">
          {kinds.map((kind) => (
            <span key={kind} className="empty-kind">
              {kind}
            </span>
          ))}
        </div>
        <div className="empty-text">
          {tr('Nothing to drag? Use "{0}" or "{1}" below.', tr("Manage Steam"), tr("New Profile...").replace(/(\.\.\.|…)$/, ""))}
        </div>
      </div>
    </div>
  );
}
