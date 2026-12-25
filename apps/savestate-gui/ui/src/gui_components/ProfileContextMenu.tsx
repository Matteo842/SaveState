// ProfileContextMenu.tsx — the right-click menu of the profile table (3.x
// `MainWindow._on_profile_table_context_menu`). Same items in the same
// order, in three versions: a profile, a group, several rows. "Upload to
// Cloud" is there only while a cloud is connected.

import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { ProfileRow } from "../api/types";
import { tr } from "../common/i18n";
import { useLayer } from "../controller/layers";
import { FolderGlyph, Icon } from "./svg_icons";

interface Item {
  label: string;
  icon?: ReactNode;
  tooltip?: string;
  disabled?: boolean;
  onClick: () => void;
}

type Entry = Item | "separator";

export interface MenuActions {
  edit: (row: ProfileRow) => void;
  note: (row: ProfileRow) => void;
  /** Uploads the selected rows. */
  upload: () => void;
  createGroup: () => void;
  editGroup: (row: ProfileRow) => void;
  ungroup: (row: ProfileRow) => void;
  shortcut: (row: ProfileRow) => void;
  playnite: (row: ProfileRow) => void;
  heroic: (row: ProfileRow) => void;
}

interface Props {
  row: ProfileRow;
  /** Number of selected rows (3.x shows "Create Group" with more than one). */
  selectionCount: number;
  /** "Upload to Cloud": missing when no cloud is set up, grey during a
   *  transfer. Without a connection it connects first (3.x hid it). */
  cloud: "off" | "ready" | "busy";
  x: number;
  y: number;
  actions: MenuActions;
  onClose: () => void;
}

/** Playnite exists only on Windows (3.x checks `platform.system()`). */
const WINDOWS = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

export function ProfileContextMenu({ row, selectionCount, cloud, x, y, actions, onClose }: Props) {
  const menu = useRef<HTMLDivElement>(null);
  useLayer(menu);
  const [place, setPlace] = useState({ left: x, top: y });
  const note: Item = {
    label: row.note ? tr("Edit Note") : tr("Add Note"),
    icon: <Icon name="note" size={16} />,
    tooltip: tr("Add or edit a text note for this profile"),
    onClick: () => actions.note(row),
  };
  const notes: Entry[] =
    cloud === "off"
      ? [note]
      : [
          note,
          {
            label: tr("Upload to Cloud"),
            icon: <Icon name="cloud" size={16} />,
            tooltip: tr("Upload the local backups of the selected profiles to the connected cloud"),
            disabled: cloud === "busy",
            onClick: actions.upload,
          },
        ];
  const launchers = (group: boolean): Entry[] => [
    {
      label: tr("Create Backup Shortcut"),
      icon: <Icon name="desktopShortcut" size={16} />,
      tooltip: group
        ? tr("Creates a desktop shortcut to quickly backup all profiles in this group")
        : tr("Creates a desktop shortcut to quickly run a backup for this profile"),
      onClick: () => actions.shortcut(row),
    },
    ...(WINDOWS
      ? [
          {
            label: tr("Playnite Script"),
            icon: <Icon name="playnite" size={16} />,
            tooltip: group
              ? tr("Generate a script to auto-backup this group when games close in Playnite")
              : tr("Generate a script to auto-backup when this game closes in Playnite"),
            onClick: () => actions.playnite(row),
          },
        ]
      : []),
    {
      label: tr("Heroic Script"),
      icon: <Icon name="heroic" size={16} />,
      tooltip: group
        ? tr("Generate a script file to auto-backup this group when games close in Heroic")
        : tr("Generate a script file to auto-backup when this game closes in Heroic"),
      onClick: () => actions.heroic(row),
    },
  ];

  // As 3.x, the group version only when the group alone is selected.
  const entries: Entry[] =
    row.isGroup && selectionCount === 1
      ? [
          {
            label: tr("Edit Group"),
            icon: <FolderGlyph size={16} />,
            tooltip: tr("Edit the profiles in this group"),
            onClick: () => actions.editGroup(row),
          },
          {
            label: tr("Ungroup"),
            tooltip: tr("Dissolve this group, making member profiles visible again"),
            onClick: () => actions.ungroup(row),
          },
          "separator",
          ...notes,
          "separator",
          ...launchers(true),
        ]
      : [
          // 3.x opened the profile editor on a group here, without its values.
          { label: tr("Edit Profile"), onClick: () => (row.isGroup ? actions.editGroup(row) : actions.edit(row)) },
          "separator",
          ...notes,
          "separator",
          ...(selectionCount > 1
            ? [
                {
                  label: tr("Create Group ({0} profiles)", selectionCount),
                  icon: <FolderGlyph size={16} />,
                  tooltip: tr("Create a group containing the selected profiles"),
                  onClick: actions.createGroup,
                },
                "separator" as const,
              ]
            : []),
          ...launchers(row.isGroup),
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
            className="context-item"
            title={entry.tooltip}
            disabled={entry.disabled}
            onClick={() => {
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
