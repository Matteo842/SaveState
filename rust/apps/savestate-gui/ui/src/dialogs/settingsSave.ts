// settingsSave.ts — saving the settings with the questions about the backup
// folder (3.x gui_handlers.py `handle_settings_save` and settings_dialog.py
// `accept_settings`): the settings panel and the first launch share them.

import { asErrorView, type SettingsEdit, type SettingsView } from "../api/types";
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
 *  the user knows why. `failure`: the text for any other error. */
export async function saveWithQuestions(
  edit: SettingsEdit,
  save: (edit: SettingsEdit) => Promise<unknown>,
  ask: (options: MessageOptions) => Promise<string | null>,
  failure: string,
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
          text: tr("The path '{0}' does not exist.\nDo you want to create it?", detail),
          icon: "question",
          buttons: yesNo(true),
        });
        if (answer !== "yes") return false;
        wanted = { ...wanted, createDir: true };
        continue;
      }
      switch (problem.code) {
        case "pathEmpty":
          await ask({ title: tr("Path Error"), text: tr("The path cannot be empty."), icon: "warning" });
          break;
        case "pathIsRoot":
          await ask({
            title: tr("Path Error"),
            text: tr(
              "Cannot use a drive root ('{0}') as the save folder for '{1}'.\nPlease choose or create a specific subfolder.",
              detail,
              "Settings",
            ),
            icon: "warning",
          });
          break;
        case "pathNotFound":
          await ask({ title: tr("Path Error"), text: tr("The specified path does not exist:\n'{0}'", detail), icon: "warning" });
          break;
        case "io":
          await ask({
            title: tr("Creation Failed"),
            text: tr("Failed to create directory '{0}'.\n\nError: {1}", detail, problem.message),
            icon: "critical",
          });
          break;
        case "busy":
          await ask({
            title: tr("Operation in Progress"),
            text: tr("A backup, a restore or a cloud transfer is running. Wait for it to finish, then try again."),
            icon: "warning",
          });
          break;
        default:
          await ask({ title: tr("Save Error"), text: `${failure}\n\n${problem.message}`, icon: "warning" });
      }
      return false;
    }
  }
}
