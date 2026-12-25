// model.ts — what the buttons of a controller are called, their colors and
// actions (3.x gui_components/controller_panel.py), and the rule that says
// where a move goes. No page here, so everything can be tested alone.

import type { ControllerDirection } from "../api/types";
import { tr } from "../common/i18n";

/** The buttons that can have an action, in the order of the panel. */
export const PAD_BUTTONS = ["A", "B", "X", "Y", "Start", "View/Select", "LB", "RB", "LT+RT"] as const;

/** `CTRL_ACTION_LABELS` of 3.x: value in settings.json, English text. */
export const PAD_ACTIONS: { value: string; label: () => string }[] = [
  { value: "", label: () => tr("(None — disabled)") },
  { value: "backup", label: () => tr("Backup") },
  { value: "restore", label: () => tr("Restore") },
  { value: "manage_backups", label: () => tr("Manage Backups") },
  { value: "backup_all", label: () => tr("Backup all profiles") },
  { value: "context_menu", label: () => tr("Open context menu") },
  { value: "back", label: () => tr("Back / Close panel") },
  { value: "delete", label: () => tr("Delete profile") },
  { value: "page_up", label: () => tr("Page up") },
  { value: "page_down", label: () => tr("Page down") },
];

/** What a shortcut can do, and the ones that can have a profile. */
export const SHORTCUT_ACTIONS = ["", "backup", "restore", "manage_backups", "backup_all", "context_menu", "delete"];
export const PROFILE_ACTIONS = new Set(["backup", "restore", "manage_backups", "context_menu", "delete"]);
export const MAX_SHORTCUTS = 3;
export const MAX_SHORTCUT_BUTTONS = 3;

/** `CTRL_DEFAULT_MAPPINGS` of 3.x, until the settings are read. */
export const DEFAULT_MAPPINGS: Record<string, string> = {
  A: "backup",
  B: "back",
  X: "restore",
  Y: "manage_backups",
  Start: "context_menu",
  "View/Select": "delete",
  LB: "page_up",
  RB: "page_down",
  "LT+RT": "backup_all",
};

/** Rows of a "page" (3.x). */
export const PAGE_ROWS = 5;

const COLORS: Record<string, string> = {
  A: "#1E8449",
  B: "#922B21",
  X: "#1A5276",
  Y: "#7D6608",
  Start: "#1E8449",
  "View/Select": "#616A6B",
  LB: "#4A235A",
  RB: "#4A235A",
  LT: "#784212",
  RT: "#784212",
  "LT+RT": "#784212",
};

export function badgeColor(button: string): string {
  return COLORS[button] ?? "#555555";
}

/** At most two letters fit in the circle: "Start" is "St". */
export function badgeText(button: string): string {
  const arrow = { "D-Up": "↑", "D-Down": "↓", "D-Left": "←", "D-Right": "→" }[button];
  return arrow ?? (button.length > 2 ? button.slice(0, 2) : button);
}

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** Two things that touch or overlap by a pixel are still one after the other. */
const OVERLAP = 3;

/** The one of `others` a move goes to, or -1. The nearest in that direction;
 *  for one that is not in the same column the way aside counts half (more, and a
 *  row with one button at its end would be skipped). A button drawn inside
 *  another one (the arrow of "Game process") is to the right of it. */
export function nextIn(to: ControllerDirection, from: Rect, others: Rect[]): number {
  const vertical = to === "up" || to === "down";
  let best = -1;
  let bestScore = Infinity;
  const inside = (inner: Rect, outer: Rect) =>
    inner.left > outer.left && inner.right < outer.right && inner.top > outer.top && inner.bottom < outer.bottom;
  const nested = others.findIndex((other) => (to === "right" && inside(other, from)) || (to === "left" && inside(from, other)));
  if (nested >= 0) return nested;
  others.forEach((other, index) => {
    const ahead =
      to === "down"
        ? other.top - from.bottom
        : to === "up"
          ? from.top - other.bottom
          : to === "right"
            ? other.left - from.right
            : from.left - other.right;
    if (ahead < -OVERLAP) return;
    const [start, end, otherStart, otherEnd] = vertical
      ? [from.left, from.right, other.left, other.right]
      : [from.top, from.bottom, other.top, other.bottom];
    const aside = Math.max(0, otherStart - end, start - otherEnd);
    const centers = Math.abs((start + end) / 2 - (otherStart + otherEnd) / 2);
    // To the side, things of another row are not "next".
    if (!vertical && aside > 0) return;
    const score = Math.max(0, ahead) + aside / 2 + centers / 20;
    if (score < bestScore) {
      best = index;
      bestScore = score;
    }
  });
  return best;
}
