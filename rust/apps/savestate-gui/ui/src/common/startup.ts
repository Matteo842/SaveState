// startup.ts — the words for the problems found in the configuration
// (ss-service `ConfigProblem`).

import type { ConfigProblem } from "../api/types";
import { baseName } from "./format";
import { tr } from "./i18n";

const MAX_NAMES = 8;

/** "a, b, c, +4" */
export function shortList(items: string[]): string {
  const shown = items.slice(0, MAX_NAMES).join(", ");
  return items.length > MAX_NAMES ? `${shown}, +${items.length - MAX_NAMES}` : shown;
}

export function problemText(problem: ConfigProblem): string {
  const file = baseName(problem.file);
  switch (problem.code) {
    case "broken":
      return tr("'{0}' is damaged and cannot be read. A copy of it was kept:\n{1}", file, problem.copy ?? "");
    case "brokenNotCopied":
      return tr("'{0}' is damaged and cannot be read. SaveState will not write over it:\n{1}", file, problem.file);
    case "tooNew":
      return tr("'{0}' was saved by a newer version of SaveState. This version will not write over it:\n{1}", file, problem.file);
    case "profilesUnreadable":
      return tr("These profiles cannot be read. They stay in the file, but SaveState does not show them:\n{0}", shortList(problem.items));
    case "valuesIgnored":
      return tr("Some settings were not valid, so the default values are used:\n{0}", shortList(problem.items));
    case "pointerUnreadable":
      return tr("The portable mode file cannot be read, so the settings of this computer are used:\n{0}", problem.file);
    default:
      return tr("'{0}' cannot be opened. SaveState will not write over it:\n{1}", file, problem.file);
  }
}

/** The same problems at every start are told once: this text changes with them. */
export function notesKey(notes: ConfigProblem[]): string {
  return JSON.stringify(notes.map(({ code, file, items }) => [code, file, items]));
}
