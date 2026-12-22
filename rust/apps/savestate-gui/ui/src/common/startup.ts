// startup.ts — the words for the problems found in the configuration
// (ss-service `ConfigProblem`).

import type { ConfigProblem } from "../api/types";
import { baseName, escapeHtml } from "./format";
import { tr } from "./i18n";

const MAX_NAMES = 8;

/** "a, b, c, +4" */
export function shortList(items: string[]): string {
  const shown = items.slice(0, MAX_NAMES).join(", ");
  return items.length > MAX_NAMES ? `${shown}, +${items.length - MAX_NAMES}` : shown;
}

/** With <b>; the names in it are escaped. */
export function problemText(problem: ConfigProblem): string {
  const file = escapeHtml(baseName(problem.file));
  const whole = escapeHtml(problem.file);
  switch (problem.code) {
    case "broken":
      return tr("<b>'{0}' is damaged and cannot be read.</b> A copy of it was kept:\n{1}", file, escapeHtml(problem.copy ?? ""));
    case "brokenNotCopied":
      return tr("<b>'{0}' is damaged and cannot be read.</b> SaveState will not write over it:\n{1}", file, whole);
    case "tooNew":
      return tr("<b>'{0}' was saved by a newer version of SaveState.</b> This version will not write over it:\n{1}", file, whole);
    case "profilesUnreadable":
      return tr("<b>These profiles cannot be read.</b> They stay in the file, but SaveState does not show them:\n{0}", escapeHtml(shortList(problem.items)));
    case "valuesIgnored":
      return tr("<b>Some settings were not valid, so the default values are used:</b>\n{0}", escapeHtml(shortList(problem.items)));
    case "pointerUnreadable":
      return tr("<b>The portable mode file cannot be read, so the settings of this computer are used:</b>\n{0}", whole);
    default:
      return tr("<b>'{0}' cannot be opened.</b> SaveState will not write over it:\n{1}", file, whole);
  }
}

/** The same problems at every start are told once: this text changes with them. */
export function notesKey(notes: ConfigProblem[]): string {
  return JSON.stringify(notes.map(({ code, file, items }) => [code, file, items]));
}
