// ProfileContextMenu.tsx — the right-click menu of the profile table (3.x
// `MainWindow._on_profile_table_context_menu`). Same items in the same
// order; only "Edit Profile" works in 4.0 so far, the others keep their
// place, disabled, with the "Not Implemented" tooltip.

import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { ProfileRow } from "../api/types";
import { tr } from "../common/i18n";
import { FolderGlyph, Icon } from "./svg_icons";

interface Item {
  label: string;
  icon?: ReactNode;
  tooltip?: string;
  onClick?: () => void;
}

type Entry = Item | "separator";

interface Props {
  row: ProfileRow;
  /** Number of selected rows (3.x shows "Create Group" with more than one). */
  selectionCount: number;
  x: number;
  y: number;
  notPorted: string;
  onEdit: (row: ProfileRow) => void;
  onClose: () => void;
}

/** Playnite exists only on Windows (3.x checks `platform.system()`). */
const WINDOWS = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

export function ProfileContextMenu({ row, selectionCount, x, y, notPorted, onEdit, onClose }: Props) {
  const menu = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: x, top: y });
  const off = (label: string, icon?: ReactNode, tooltip?: string): Item => ({
    label,
    icon,
    tooltip: tooltip ? `${tooltip}\n${notPorted}` : notPorted,
  });
  const note = off(
    row.note ? tr("Edit Note") : tr("Add Note"),
    <Icon name="note" size={16} />,
    tr("Add or edit a text note for this profile"),
  );
  const shortcutIcon = <Icon name="desktopShortcut" size={16} />;
  const playniteIcon = <Icon name="playnite" size={16} />;
  const heroicIcon = <Icon name="heroic" size={16} />;

  const entries: Entry[] = row.isGroup
    ? [
        off(tr("Edit Group"), <FolderGlyph size={16} />, tr("Edit the profiles in this group")),
        off(tr("Ungroup"), undefined, tr("Dissolve this group, making member profiles visible again")),
        "separator",
        note,
        "separator",
        off(tr("Create Backup Shortcut"), shortcutIcon, tr("Creates a desktop shortcut to quickly backup all profiles in this group")),
        ...(WINDOWS
          ? [off(tr("Playnite Script"), playniteIcon, tr("Generate a script to auto-backup this group when games close in Playnite"))]
          : []),
        off(tr("Heroic Script"), heroicIcon, tr("Generate a script file to auto-backup this group when games close in Heroic")),
      ]
    : [
        { label: tr("Edit Profile"), onClick: () => onEdit(row) },
        "separator",
        note,
        "separator",
        ...(selectionCount > 1
          ? [
              off(
                tr("Create Group ({0} profiles)", selectionCount),
                <FolderGlyph size={16} />,
                tr("Create a group containing the selected profiles"),
              ),
              "separator" as const,
            ]
          : []),
        off(tr("Create Backup Shortcut"), shortcutIcon, tr("Creates a desktop shortcut to quickly run a backup for this profile")),
        ...(WINDOWS
          ? [off(tr("Playnite Script"), playniteIcon, tr("Generate a script to auto-backup when this game closes in Playnite"))]
          : []),
        off(tr("Heroic Script"), heroicIcon, tr("Generate a script file to auto-backup when this game closes in Heroic")),
      ];

  // Keep the menu inside the window (Qt moves it the same way).
  useLayoutEffect(() => {
    const box = menu.current?.getBoundingClientRect();
    if (!box) return;
    setPlace({
      left: Math.max(0, Math.min(x, window.innerWidth - box.width)),
      top: Math.max(0, y + box.height > window.innerHeight ? y - box.height : y),
    });
  }, [x, y]);

  // A click elsewhere, Esc, or leaving the window closes it.
  useEffect(() => {
    const close = (event: Event) => {
      if (event instanceof KeyboardEvent && event.key !== "Escape") return;
      if (event instanceof MouseEvent && menu.current?.contains(event.target as Node)) return;
      onClose();
    };
    window.addEventListener("mousedown", close, true);
    window.addEventListener("keydown", close, true);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("mousedown", close, true);
      window.removeEventListener("keydown", close, true);
      window.removeEventListener("blur", close);
    };
  }, [onClose]);

  return (
    <div ref={menu} className="context-menu" role="menu" style={place} onContextMenu={(event) => event.preventDefault()}>
      {entries.map((entry, index) =>
        entry === "separator" ? (
          <div key={`sep-${index}`} className="context-separator" role="separator" />
        ) : (
          <button
            key={entry.label}
            type="button"
            role="menuitem"
            // aria-disabled, not disabled: a disabled button shows no tooltip.
            className={`context-item ${entry.onClick ? "" : "disabled"}`}
            aria-disabled={!entry.onClick}
            title={entry.tooltip}
            onClick={() => {
              if (!entry.onClick) return;
              onClose();
              entry.onClick();
            }}
          >
            <span className="context-icon">{entry.icon}</span>
            {entry.label}
          </button>
        ),
      )}
    </div>
  );
}
