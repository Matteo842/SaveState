// StartupDialog.tsx — the questions before the Home (3.x main.py
// `ask_portable_settings_missing` and backup/backup_dir_validator.py): the
// portable settings are not there, a portable configuration without its
// pointer, broken files, the backup folder is gone; and what 4.0 says about
// SaveState 3 (the copy of its files, that it is open). The first launch has
// a dialog of its own.
//
// While the question is about something that can come back (a drive that is
// not ready) or end (SaveState 3 is open), the page looks again by itself (Startup.tsx) and the dialog
// goes away alone. 3.x needed "Retry", and for the backup folder a restart.

import { useState, type ReactNode } from "react";
import type { Service } from "../api/service";
import { asErrorView, type StartupAnswer, type StartupQuestion } from "../api/types";
import { baseName } from "../common/format";
import { tr } from "../common/i18n";
import { problemText } from "../common/startup";
import { Dialog, type MessageOptions } from "./Dialog";

interface Props {
  service: Service;
  question: Exclude<StartupQuestion, { kind: "firstLaunch" }>;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** Something changed: look again. */
  onAnswered: () => void;
  /** Go on with the broken files. */
  onProblemsSeen: () => void;
}

interface Button {
  label: string;
  action: () => Promise<void> | void;
  confirm?: boolean;
}

export function StartupDialog({ service, question, ask, onAnswered, onProblemsSeen }: Props) {
  const [working, setWorking] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);

  const answer = async (value: StartupAnswer, failure: (message: string) => string) => {
    try {
      await service.answerStartup(value);
      onAnswered();
    } catch (error) {
      await ask({ title: tr("Error"), text: failure(asErrorView(error).message), icon: "critical" });
    }
  };
  const plain = (message: string) => message;
  const pick = (start: string | null) => service.pickFolder(tr("Select Backup Folder"), start).catch(() => null);
  const quit: Button = { label: tr("Quit"), action: () => service.quit() };

  let title: string;
  let body: ReactNode;
  let buttons: Button[];
  let icon: "information" | "warning" = "warning";
  switch (question.kind) {
    case "settingsMissing":
      title = tr("SaveState - Settings Not Found");
      body = tr(
        "SaveState is in portable mode, but its settings file can't be found:\n\n{0}\n\nThe drive may not be ready yet. Make sure it's connected, then click Retry.",
        question.file,
      );
      buttons = [
        { label: tr("Retry"), confirm: true, action: () => answer({ kind: "retry" }, plain) },
        { label: tr("Set Up Again"), action: () => answer({ kind: "setUpAgain" }, plain) },
        quit,
      ];
      break;
    case "portableFound":
      title = tr("Portable Mode");
      body = tr("Portable settings and profiles were found here:\n\n{0}\n\nDo you want to use them?", question.folder);
      buttons = [
        { label: tr("Yes"), confirm: true, action: () => answer({ kind: "usePortable" }, plain) },
        {
          label: question.perUser ? tr("Use this computer's settings") : tr("Set Up Again"),
          action: () => answer({ kind: "refusePortable" }, plain),
        },
        quit,
      ];
      break;
    case "problems": {
      title = tr("Damaged Settings");
      const broken = question.problems.some((problem) => problem.code === "broken");
      body = (
        <>
          {question.problems.map((problem) => (
            <p key={problem.file}>{problemText(problem)}</p>
          ))}
          <p>
            {question.canRestore
              ? tr("The backup folder has a good copy: you can restore it.")
              : broken
                ? tr("You can restore the copy that SaveState keeps in the backup folder.")
                : tr("Close the programs that may use the file, then click Retry.")}
          </p>
        </>
      );
      const failure = (message: string) =>
        `${tr("Could not restore configuration files.\n\nPlease check that backup files exist in the .savestate folder.")}\n\n${message}`;
      const restore = async () => {
        const folder = question.canRestore ? null : await pick(null);
        if (folder || question.canRestore) await answer({ kind: "restore", folder }, failure);
      };
      buttons = [
        ...(broken || question.canRestore
          ? [{ label: question.canRestore ? tr("Restore") : `${tr("Restore")}...`, confirm: true, action: restore }]
          : [{ label: tr("Retry"), confirm: true, action: () => answer({ kind: "retry" }, plain) }]),
        { label: tr("Continue Without Them"), action: onProblemsSeen },
        quit,
      ];
      break;
    }
    case "safetyCopyFailed":
      title = tr("Safety Copy Not Made");
      body = (
        <>
          <p>
            {tr(
              "Before using the profiles and settings of SaveState 3, SaveState makes a copy of them. This time it could not:\n\n{0}\n\nNothing was changed. Check that the disk has free space, then click Retry.",
              question.folder,
            )}
          </p>
          <p>{question.detail}</p>
        </>
      );
      buttons = [{ label: tr("Retry"), confirm: true, action: () => answer({ kind: "retry" }, plain) }, quit];
      break;
    case "from3x": {
      const { copy, running } = question;
      title = copy ? tr("Coming from SaveState 3") : tr("SaveState 3 Is Open");
      const seen = () => answer({ kind: "from3xSeen" }, plain);
      if (!running) icon = "information";
      body = (
        <>
          {running && (
            <p>
              <b>{tr("SaveState 3 is open now.")}</b> {tr("Close it before you go on, also from its icon near the clock.")}
            </p>
          )}
          {copy && <p>{tr("This version uses your profiles and settings of SaveState 3. A copy of the old files is here:\n\n{0}", copy)}</p>}
          <p>{tr("Don't use SaveState 3 together with this version: each one would overwrite the changes of the other.")}</p>
        </>
      );
      buttons = running
        ? [{ label: tr("Continue Anyway"), action: seen }, quit]
        : [{ label: tr("OK"), confirm: true, action: seen }];
      break;
    }
    default: {
      title = tr("Backup Folder Not Found");
      const { folder, elsewhere } = question;
      const chosen = picked && elsewhere.includes(picked) ? picked : elsewhere[0];
      const failure = (message: string) => tr("Cannot create folder:\n{0}", message);
      const take = (path: string, create = false) => answer({ kind: "backupFolder", folder: path, create }, create ? failure : plain);
      const browse = async () => {
        const path = await pick(null);
        if (path) await take(path);
      };
      const missing = tr("The backup folder could not be found at:\n{0}\n\n", folder);
      if (elsewhere.length) {
        body = (
          <>
            {missing}
            {tr("However, a folder named '{0}' was found on other drives.\n", baseName(folder))}
            {tr("Would you like to use one of these locations instead?\n\n")}
            <div className="startup-places" role="radiogroup">
              {elsewhere.map((path) => (
                <label key={path} className="check-row">
                  <input type="radio" name="place" checked={path === chosen} onChange={() => setPicked(path)} />
                  {path}
                </label>
              ))}
            </div>
          </>
        );
        buttons = [
          { label: tr("Use Selected Location"), confirm: true, action: () => take(chosen) },
          { label: tr("Browse for Another Folder..."), action: browse },
          { label: tr("Create at Original Location"), action: () => take(folder, true) },
          quit,
        ];
      } else {
        body = (
          <>
            {missing}
            {tr("The drive may not be connected. If you connect it now, this message closes by itself.")}
          </>
        );
        buttons = [
          { label: tr("Browse..."), confirm: true, action: browse },
          { label: tr("Create Folder"), action: () => take(folder, true) },
          quit,
        ];
      }
    }
  }

  const press = async (button: Button) => {
    setWorking(true);
    try {
      await button.action();
    } finally {
      setWorking(false);
    }
  };
  return (
    <Dialog title={title} onClose={() => void service.quit()} width={560} className="message-box startup-dialog">
      <div className="message-content">
        <div className={`message-icon message-icon-${icon}`}>{icon === "information" ? "i" : "!"}</div>
        <div className="message-text">{body}</div>
      </div>
      <div className="dialog-buttons">
        {buttons.map((button) => (
          <button
            key={button.label}
            type="button"
            className={button.confirm ? "save-button" : undefined}
            disabled={working}
            onClick={() => void press(button)}
          >
            {button.label}
          </button>
        ))}
      </div>
    </Dialog>
  );
}
