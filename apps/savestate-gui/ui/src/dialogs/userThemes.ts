// userThemes.ts — "Import...", "Export..." and "Delete" of the section
// "Themes", with their questions. They work at once; which theme is in use
// waits for Save (SettingsDialog.tsx). Every step leaves a line in the log,
// never the content of a file.

import type { Service } from "../api/service";
import { asErrorView, type PickedTheme, type ThemesInUse } from "../api/types";
import { errorHtml } from "../common/errors";
import { escapeHtml } from "../common/format";
import { tr, trn } from "../common/i18n";
import { logLine } from "../common/log";
import { dropUserTheme, putUserTheme, takenIds, themeName, THEMES, userThemes } from "../common/theme";
import type { Refusal, Theme } from "../common/themeFile";
import { fileNameOf, planImport, themeText, toExport } from "../common/userThemes";
import { deleteOrCancel, type MessageOptions } from "./Dialog";

export interface ThemeDeps {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** A theme changed side or is gone: what is in use now. */
  onInUse: (inUse: ThemesInUse) => void;
}

/** Writes a theme and puts it in the list. */
export async function writeTheme({ service, onInUse }: Omit<ThemeDeps, "ask">, theme: Theme): Promise<void> {
  const inUse = await service.saveUserTheme(theme.id, theme.base, themeText(theme));
  putUserTheme(theme);
  onInUse(inUse);
}

/** Why a file did not become a theme. `name`: of the file, escaped. */
function refusal(name: string, why: Refusal | "unreadable"): string {
  switch (why) {
    case "newer":
      return tr("<b>{0}</b> was made with a newer SaveState. Update SaveState, then import it again.", name);
    case "incomplete":
      return tr("<b>{0}</b> is a theme with something missing. Ask for the file again.", name);
    case "tooBig":
      return tr("<b>{0}</b> is too big to be a theme.", name);
    case "unreadable":
      return tr("<b>{0}</b> cannot be read.", name);
    case "notATheme":
      return tr("<b>{0}</b> is not a theme of SaveState.", name);
  }
}

/** One file. The theme to show, if any; `notes` are told all together. */
async function importOne(deps: ThemeDeps, { name, text, problem }: PickedTheme, notes: string[]): Promise<Theme | null> {
  const file = JSON.stringify(name);
  const refused = (why: Refusal | "unreadable", log: string) => {
    logLine("warning", `Theme file ${file} refused: ${log}`);
    notes.push(refusal(escapeHtml(name), why));
    return null;
  };
  if (text === null) {
    const why = problem === "themeTooBig" ? "tooBig" : problem === "notATheme" ? "notATheme" : "unreadable";
    return refused(why, problem ?? "it cannot be read");
  }
  const { plan, leftOut, problems } = planImport(text, THEMES, userThemes(), takenIds());
  if (plan.kind === "refused") return refused(plan.why, problems.at(-1) ?? plan.why);
  if (plan.kind === "there") {
    logLine("info", `Theme file ${file}: "${plan.theme.id}" is already there, the same`);
    notes.push(tr("The theme <b>{0}</b> is already in the list.", escapeHtml(themeName(plan.theme))));
    return plan.theme;
  }
  let { theme } = plan;
  if (plan.kind === "sameId") {
    const answer = await deps.ask({
      title: tr("Import themes"),
      text: tr("<b>You already have another version of {0}.</b> Keep both, or replace yours with the one of the file?", escapeHtml(plan.mine.name)),
      rich: true,
      icon: "question",
      buttons: [
        { id: "yes", label: tr("Keep both"), isDefault: true },
        { id: "replace", label: tr("Replace"), danger: true },
        { id: "no", label: tr("Cancel"), reject: true },
      ],
    });
    if (answer === "yes") theme = plan.both;
    else if (answer !== "replace") return null;
  }
  try {
    await writeTheme(deps, theme);
  } catch (error) {
    const view = asErrorView(error);
    logLine("error", `Theme file ${file} not imported: ${view.message}`);
    notes.push(`${tr("<b>{0}</b> was not imported.", escapeHtml(name))} ${errorHtml(view)}`);
    return null;
  }
  logLine("info", `Theme imported from ${file} as "${theme.id}"${problems.length > 0 ? `: ${problems.slice(0, 5).join("; ")}` : ""}`);
  if (leftOut > 0) {
    notes.push(
      trn(
        "<b>{1}</b> was imported. {0} of its colors was wrong and is not in it.",
        "<b>{1}</b> was imported. {0} of its colors were wrong and are not in it.",
        leftOut,
        escapeHtml(theme.name),
      ),
    );
  }
  return theme;
}

/** "Import...": one or more files. The last theme that is there now. */
export async function importThemes(deps: ThemeDeps): Promise<Theme | null> {
  const { service, ask } = deps;
  const title = tr("Import themes");
  let picked: PickedTheme[] | null;
  try {
    picked = await service.pickThemes(title, tr("Themes of SaveState"));
  } catch (error) {
    await ask({ title, text: errorHtml(asErrorView(error)), rich: true, icon: "warning" });
    return null;
  }
  if (!picked) return null;
  logLine("info", `Import of themes: files chosen: ${picked.length}`);
  const notes: string[] = [];
  let last: Theme | null = null;
  for (const file of picked) last = (await importOne(deps, file, notes)) ?? last;
  if (notes.length > 0) await ask({ title, text: notes.join("<br><br>"), rich: true, icon: "warning" });
  return last;
}

/** "Export...": one file to give to somebody. */
export async function exportTheme({ service, ask }: Omit<ThemeDeps, "onInUse">, theme: Theme): Promise<void> {
  const title = tr("Export theme");
  try {
    const path = await service.exportTheme(title, tr("Themes of SaveState"), fileNameOf(themeName(theme)), themeText(toExport(theme)));
    if (path === null) return;
    logLine("info", `Theme "${theme.id}" exported to ${path}`);
    await ask({
      title,
      text: tr('<b>The theme is in this file:</b><br>{0}<br><br>Who gets it can add it with "Import...".', escapeHtml(path)),
      rich: true,
      icon: "information",
    });
  } catch (error) {
    const view = asErrorView(error);
    logLine("error", `Theme "${theme.id}" not exported: ${view.message}`);
    await ask({ title, text: errorHtml(view), rich: true, icon: "warning" });
  }
}

/** "Delete". `back`: the name of the theme SaveState goes back to, when this
 *  one is in use. True when it is gone. */
export async function deleteTheme({ service, ask, onInUse }: ThemeDeps, theme: Theme, back: string | null): Promise<boolean> {
  const title = tr("Delete theme");
  const question = tr("<b>Delete the theme {0}?</b> It cannot be taken back.", escapeHtml(theme.name));
  const answer = await ask({
    title,
    text: back === null ? question : `${question}<br><br>${tr("You are using it: SaveState goes back to {0}.", back)}`,
    rich: true,
    icon: "warning",
    buttons: deleteOrCancel(),
  });
  if (answer !== "yes") return false;
  try {
    const inUse = await service.deleteUserTheme(theme.id);
    onInUse(inUse);
    dropUserTheme(theme.id);
  } catch (error) {
    const view = asErrorView(error);
    logLine("error", `Theme "${theme.id}" not deleted: ${view.message}`);
    await ask({ title, text: errorHtml(view), rich: true, icon: "warning" });
    return false;
  }
  logLine("info", `Theme "${theme.id}" deleted`);
  return true;
}
