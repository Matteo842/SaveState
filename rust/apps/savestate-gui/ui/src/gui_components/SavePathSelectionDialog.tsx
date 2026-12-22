// SavePathSelectionDialog.tsx — "Confirm Save Path": the folders the search
// found, best first, plus "[Enter Manually...]" (3.x
// gui_components/save_path_selection_dialog.py, 08-ui-ux.md §14). The shown
// path is shortened with its first part in bold; the pill on the right
// says whether the folder seems to hold saves. Developer mode adds the
// score of each folder.

import { useEffect, useRef, useState } from "react";
import type { FoundPath } from "../api/types";
import { developerMode } from "../common/developer";
import { escapeHtml } from "../common/format";
import { tr } from "../common/i18n";
import { Dialog, Rich } from "../dialogs/Dialog";

/** The same Windows folder: capital letters and the kind of slash do not count. */
export function samePath(a: string, b: string): boolean {
  const plain = (path: string) => path.replace(/[\\/]+/g, "/").replace(/\/$/, "").toLowerCase();
  return plain(a) === plain(b);
}

/** The answer: a folder, "manual", or null for Cancel. */
export type PathChoice = string | "manual" | null;

function PathText({ entry }: { entry: FoundPath }) {
  return (
    <>
      {entry.prefix && <b>{entry.prefix}</b>}
      {entry.rest}
      {developerMode() && <span className="path-score">{tr(" (Score: {0})", entry.score)}</span>}
    </>
  );
}

function Badge({ entry }: { entry: FoundPath | null }) {
  if (!entry) return <span className="path-badge unknown">{tr("manual")}</span>;
  if (entry.hasSaves === true) {
    return (
      <span className="path-badge green" title={tr("Save files detected in this folder (by quick scan).")}>
        {tr("saves inside")}
      </span>
    );
  }
  if (entry.hasSaves === false) {
    return (
      <span className="path-badge grey" title={tr("No common save files found at top-level.")}>
        {tr("no saves detected")}
      </span>
    );
  }
  return (
    <span className="path-badge unknown" title={tr("Could not detect save files quickly. It may still be correct.")}>
      {tr("unknown")}
    </span>
  );
}

export function SavePathSelectionDialog({
  paths,
  profileName,
  current: used,
  onDone,
}: {
  paths: FoundPath[];
  profileName: string;
  /** The folder the profile has now: selected when the search found it too. */
  current?: string;
  onDone: (choice: PathChoice) => void;
}) {
  // Index `paths.length` is "[Enter Manually...]".
  const [index, setIndex] = useState(() => Math.max(0, paths.findIndex((entry) => used !== undefined && samePath(entry.path, used))));
  const [open, setOpen] = useState(false);
  const combo = useRef<HTMLButtonElement>(null);
  useEffect(() => combo.current?.focus(), []);
  const current = paths[index] ?? null;
  const accept = () => onDone(current ? current.path : "manual");
  const move = (step: number) => setIndex((now) => Math.min(paths.length, Math.max(0, now + step)));

  return (
    <Dialog title={tr("Confirm Save Path")} onClose={() => onDone(null)} minWidth={500} className="path-choice-dialog">
      <div className="save-path-prompt">
        <Rich
          text={tr(
            "<b>Which of these folders holds the saves of '{0}'?</b> The most likely one is the first.",
            escapeHtml(profileName),
          )}
        />
      </div>
      {/* Never change an existing profile without saying what it has now. */}
      {used !== undefined && (current === null || !samePath(current.path, used)) && (
        <div className="save-path-now">
          {tr("The profile now uses this folder:")}
          <div>{used}</div>
        </div>
      )}
      <div className="dialog-row">
        <div className="path-combo-box">
          <button
            ref={combo}
            type="button"
            className="path-combo"
            title={current?.path}
            onClick={() => setOpen(!open)}
            onKeyDown={(event) => {
              if (event.key === "ArrowDown") move(1);
              else if (event.key === "ArrowUp") move(-1);
              else if (event.key === "Enter" && !open) accept();
              else return;
              event.preventDefault();
            }}
          >
            <span className="path-combo-text">{current ? <PathText entry={current} /> : tr("[Enter Manually...]")}</span>
            <span className="path-combo-arrow">▾</span>
          </button>
          {open && (
            <div className="path-combo-list" role="listbox" data-pad-popup>
              {[...paths, null].map((entry, row) => (
                <div
                  key={entry?.path ?? "manual"}
                  role="option"
                  aria-selected={row === index}
                  className={`path-combo-item ${row === index ? "selected" : ""}`}
                  title={entry?.path}
                  onMouseDown={(event) => {
                    event.preventDefault();
                    setIndex(row);
                    setOpen(false);
                  }}
                >
                  {entry ? <PathText entry={entry} /> : tr("[Enter Manually...]")}
                </div>
              ))}
            </div>
          )}
        </div>
        <Badge entry={current} />
      </div>
      <div className="dialog-buttons">
        <button type="button" className="save-button" onClick={accept}>
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
