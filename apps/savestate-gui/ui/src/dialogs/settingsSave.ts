// settingsSave.ts — saving the settings with the questions about the backup
// folder (3.x gui_handlers.py `handle_settings_save` and settings_dialog.py
// `accept_settings`): the settings panel and the first launch share them.

import { asErrorView, type SettingsEdit, type SettingsView } from "../api/types";
import { errorBox } from "../common/errors";
import { escapeHtml } from "../common/format";
import { tr } from "../common/i18n";
import { type MessageOptions, yesNo } from "./Dialog";

export function editOf(view: SettingsView): SettingsEdit {
  return {
    backupBaseDir: view.backupBaseDir,
    createDir: false,
    maxBackups: view.maxBackups,
    maxSourceSizeMb: view.maxSourceSizeMb,
    compression: view.compression,
    checkFreeSpace: view.checkFreeSpace,
    checkUpdates: view.checkUpdates,
    shortenPaths: view.shortenPaths,
    showProfileIcons: view.showProfileIcons,
    minimizeToTray: view.minimizeToTray,
    disableAutoBackup: false,
  };
}

/** Calls `save` until it works or the user stops. false = not saved, and
 *  the user knows why. */
export async function saveWithQuestions(
  edit: SettingsEdit,
  save: (edit: SettingsEdit) => Promise<unknown>,
  ask: (options: MessageOptions) => Promise<string | null>,
): Promise<boolean> {
  let wanted = edit;
  for (;;) {
    try {
      await save(wanted);
      return true;
    } catch (error) {
      const problem = asErrorView(error);
      const detail = problem.details[0] ?? edit.backupBaseDir;
      if (problem.code === "pathNotFound" && !wanted.createDir) {
        const answer = await ask({
          title: tr("Create Directory?"),
          text: tr("<b>This folder does not exist. Create it?</b>\n\n{0}", escapeHtml(detail)),
          rich: true,
          icon: "question",
          buttons: yesNo(true),
        });
        if (answer !== "yes") return false;
        wanted = { ...wanted, createDir: true };
        continue;
      }
      const title = problem.code === "busy" ? tr("Operation in Progress") : tr("Save Error");
      await ask({ title, text: errorBox(problem), rich: true, icon: "warning" });
      return false;
    }
  }
}
