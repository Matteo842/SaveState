// ProfileListManager.tsx — the Profiles table of the Home
// (gui_components/profile_list_manager.py in 3.x): favorite star, game
// icon, name, note icon, Backup Info, and the delete button on every
// selected row. One scroll box holds the header (sticky) and the rows, so
// the scrollbar runs beside both, as in 3.4.

import { type CSSProperties, useEffect, useRef, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import type { ProfileRow } from "../api/types";
import { errorLine } from "../common/errors";
import { tr } from "../common/i18n";
import { Icon, TrashIcon } from "./svg_icons";
import { useBackupInfo, useInfoWidth } from "./useBackupInfo";

export interface Selection {
  /** Selected profile ids, in table order. */
  ids: string[];
  /** The row Shift+click and the arrow keys start from. */
  anchor: string | null;
}

export const NO_SELECTION: Selection = { ids: [], anchor: null };

/**
 * The part of the selection that is on screen. The buttons work on this one:
 * 3.x also acted on the selected rows that the search had hidden. The whole
 * selection comes back when the search closes.
 */
export function visibleSelection(rows: ProfileRow[], selection: Selection): Selection {
  const shown = new Set(rows.map((row) => row.id));
  const ids = selection.ids.filter((id) => shown.has(id));
  if (ids.length === selection.ids.length) return selection;
  const { anchor } = selection;
  return { ids, anchor: anchor !== null && shown.has(anchor) ? anchor : (ids[0] ?? null) };
}

interface Props {
  rows: ProfileRow[];
  /** Also the rows the search hides: the columns do not move with it. */
  allRows?: ProfileRow[];
  /** The backups of the rows are still being counted: their texts come later. */
  counting?: boolean;
  selection: Selection;
  onSelectionChange: (selection: Selection) => void;
  onToggleFavorite: (row: ProfileRow) => void;
  onOpen: (row: ProfileRow) => void;
  /** Right click on a row (already selected by then), at the mouse position. */
  onContextMenu?: (row: ProfileRow, x: number, y: number) => void;
  iconFor: (row: ProfileRow) => ReactNode;
  /** The trash button of a selected row: deletes the whole selection. */
  onDelete: () => void;
  /** The mouse is on a note icon (null = it left), or pressed it. */
  onNoteHover: (row: ProfileRow, icon: DOMRect | null) => void;
  onNoteClick: (row: ProfileRow, icon: DOMRect) => void;
  onScroll: () => void;
  disabled?: boolean;
  /** The rows whose backups go to the cloud now, with the bar of the whole upload. */
  uploading?: { ids: readonly string[]; percent: number };
}

/** Click, Ctrl+click and Shift+click like a Qt ExtendedSelection table. */
export function nextSelection(
  rows: ProfileRow[],
  current: Selection,
  clicked: string,
  modifiers: { ctrl: boolean; shift: boolean },
): Selection {
  const order = rows.map((row) => row.id);
  if (modifiers.shift && current.anchor && order.includes(current.anchor)) {
    const from = order.indexOf(current.anchor);
    const to = order.indexOf(clicked);
    const [start, end] = from <= to ? [from, to] : [to, from];
    return { ids: order.slice(start, end + 1), anchor: current.anchor };
  }
  if (modifiers.ctrl) {
    const ids = current.ids.includes(clicked)
      ? current.ids.filter((id) => id !== clicked)
      : order.filter((id) => id === clicked || current.ids.includes(id));
    return { ids, anchor: clicked };
  }
  return { ids: [clicked], anchor: clicked };
}

export function ProfileListManager({
  rows,
  allRows,
  counting,
  selection,
  onSelectionChange,
  onToggleFavorite,
  onOpen,
  onContextMenu,
  iconFor,
  onDelete,
  onNoteHover,
  onNoteClick,
  onScroll,
  disabled,
  uploading,
}: Props) {
  const scroller = useRef<HTMLDivElement>(null);
  const multi = selection.ids.length > 1;
  const infos = useBackupInfo(rows);
  useInfoWidth(scroller, useBackupInfo(allRows ?? rows));

  // Keep the anchor row in view when the arrow keys move it.
  useEffect(() => {
    if (!selection.anchor) return;
    const row = scroller.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(selection.anchor)}"]`);
    row?.scrollIntoView({ block: "nearest" });
  }, [selection.anchor]);

  const onRowClick = (event: MouseEvent, row: ProfileRow) => {
    onSelectionChange(nextSelection(rows, selection, row.id, { ctrl: event.ctrlKey || event.metaKey, shift: event.shiftKey }));
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    if (rows.length === 0) return;
    const index = rows.findIndex((row) => row.id === selection.anchor);
    const next =
      index < 0 ? 0 : Math.max(0, Math.min(rows.length - 1, index + (event.key === "ArrowDown" ? 1 : -1)));
    const id = rows[next].id;
    onSelectionChange(event.shiftKey ? nextSelection(rows, selection, id, { ctrl: false, shift: true }) : { ids: [id], anchor: id });
  };

  return (
    <div
      className={`profile-table ${disabled ? "disabled" : ""}`}
      ref={scroller}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onScroll={onScroll}
      onMouseDown={(event) => {
        if (event.target === event.currentTarget || (event.target as HTMLElement).classList.contains("profile-rows")) {
          onSelectionChange(NO_SELECTION);
        }
      }}
    >
      <div className="profile-header" role="row">
        <div className="cell col-star" />
        <div className="cell col-name">{tr("Profile")}</div>
        <div className="cell col-info">{tr("Backup Info")}</div>
        <div className="cell col-delete" />
      </div>
      <div className="profile-rows" role="rowgroup">
        {rows.map((row, at) => {
          const info = infos[at];
          const selected = selection.ids.includes(row.id);
          const icon = iconFor(row);
          const goesUp = uploading?.ids.includes(row.id);
          return (
            <div
              key={row.id}
              data-id={row.id}
              role="row"
              aria-selected={selected}
              className={`profile-row ${selected ? (multi ? "selected multi" : "selected") : ""} ${goesUp ? "uploading" : ""}`}
              style={goesUp ? ({ "--upload-percent": `${uploading?.percent}%` } as CSSProperties) : undefined}
              onMouseDown={(event) => {
                if (event.button === 0) onRowClick(event, row);
              }}
              onDoubleClick={() => onOpen(row)}
              onContextMenu={(event) => {
                event.preventDefault();
                if (disabled || !onContextMenu) return;
                // As 3.x: a right click outside the selection selects only that row.
                if (!selected) onSelectionChange({ ids: [row.id], anchor: row.id });
                onContextMenu(row, event.clientX, event.clientY);
              }}
            >
              <div
                className="cell col-star"
                title={row.favorite ? tr("Remove from favorites") : tr("Add to favorites")}
                onMouseDown={(event) => {
                  event.stopPropagation();
                  if (event.button === 0) onToggleFavorite(row);
                }}
                onDoubleClick={(event) => event.stopPropagation()}
              >
                <Icon name={row.favorite ? "star" : "emptyStar"} size={16} />
              </div>
              <div className="cell col-name" title={row.unsupported ? errorLine({ code: "handlerMissing" }) : undefined}>
                {icon}
                <span className="profile-name">{row.name}</span>
                {row.note && (
                  <span
                    className="note-icon"
                    data-note={row.id}
                    onMouseEnter={(event) => onNoteHover(row, event.currentTarget.getBoundingClientRect())}
                    onMouseLeave={() => onNoteHover(row, null)}
                    onMouseDown={(event) => {
                      event.stopPropagation();
                      if (event.button === 0) onNoteClick(row, event.currentTarget.getBoundingClientRect());
                    }}
                    onDoubleClick={(event) => event.stopPropagation()}
                  >
                    <Icon name="note" size={18} />
                  </span>
                )}
              </div>
              <div className="cell col-info" title={counting ? undefined : info.exact}>
                {!counting && (
                  <span>
                    {info.count && <span className="info-count">{info.count}</span>}
                    {info.count && info.age && <span className="info-count"> · </span>}
                    {info.age}
                  </span>
                )}
              </div>
              <div className="cell col-delete">
                {selected && (
                  <button
                    type="button"
                    className="delete-profile"
                    tabIndex={-1}
                    title={tr("Delete profile '{0}'", row.name)}
                    onMouseDown={(event) => event.stopPropagation()}
                    onDoubleClick={(event) => event.stopPropagation()}
                    onClick={onDelete}
                  >
                    <TrashIcon size={16} />
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
