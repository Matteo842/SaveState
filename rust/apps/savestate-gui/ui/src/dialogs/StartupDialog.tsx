// StartupDialog.tsx — the questions before the Home (3.x main.py
// `ask_portable_settings_missing` and backup/backup_dir_validator.py): the
// portable settings are not there, a portable configuration without its
// pointer, broken files, the backup folder is gone; and what 4.0 says about
// SaveState 3 (the copy of its files, that it is open). The first launch has
// a dialog of its own.
//
// While the question is about something that can come back (a drive that is
// not ready) or end (SaveState 3 is open), the page looks again by itself
// (Startup.tsx) and the dialog goes away alone. 3.x needed "Retry", and for
// the backup folder a restart.

import { useState, type ReactNode } from "react";
import type { Service } from "../api/service";
import { asErrorView, type StartupAnswer, type StartupQuestion } from "../api/types";
import { errorBox } from "../common/errors";
import { baseName, escapeHtml } from "../common/format";
import { tr } from "../common/i18n";
import { problemText } from "../common/startup";
import { Dialog, Rich, type MessageOptions } from "./Dialog";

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

  const answer = async (value: StartupAnswer) => {
    try {
      await service.answerStartup(value);
      onAnswered();
    } catch (error) {
      await ask({ title: tr("Error"), text: errorBox(asErrorView(error)), rich: true, icon: "critical" });
    }
  };
  const pick = (start: string | null) => service.pickFolder(tr("Select Backup Folder"), start).catch(() => null);
  const quit: Button = { label: tr("Quit"), action: () => service.quit() };

  let title: string;
  let body: ReactNode;
  let buttons: Button[];
  let icon: "information" | "warning" = "warning";
  switch (question.kind) {
    case "settingsMissing":
      title = tr("SaveState - Settings Not Found");
      body = (
        <Rich
          text={tr(
            "<b>SaveState cannot find its settings:</b>\n\n{0}\n\nThey are in portable mode, and the drive may not be ready yet. <b>Connect it, then click Retry.</b>",
            escapeHtml(question.file),
          )}
        />
      );
      buttons = [
        { label: tr("Retry"), confirm: true, action: () => answer({ kind: "retry" }) },
        { label: tr("Set Up Again"), action: () => answer({ kind: "setUpAgain" }) },
        quit,
      ];
      break;
    case "portableFound":
      title = tr("Portable Mode");
      body = <Rich text={tr("<b>Portable settings and profiles were found. Use them?</b>\n\n{0}", escapeHtml(question.folder))} />;
      buttons = [
        { label: tr("Yes"), confirm: true, action: () => answer({ kind: "usePortable" }) },
        {
          label: question.perUser ? tr("Use this computer's settings") : tr("Set Up Again"),
          action: () => answer({ kind: "refusePortable" }),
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
            <p key={problem.file}>
              <Rich text={problemText(problem)} />
            </p>
          ))}
          <p>
            <Rich
              text={
                question.canRestore
                  ? tr("<b>The backup folder has a good copy: you can restore it.</b>")
                  : broken
                    ? tr("<b>You can restore the copy</b> that SaveState keeps in the backup folder.")
                    : tr("<b>Close the programs that may use the file,</b> then click Retry.")
              }
            />
          </p>
        </>
      );
      const restore = async () => {
        const folder = question.canRestore ? null : await pick(null);
        if (folder || question.canRestore) await answer({ kind: "restore", folder });
      };
      buttons = [
        ...(broken || question.canRestore
          ? [{ label: question.canRestore ? tr("Restore") : `${tr("Restore")}...`, confirm: true, action: restore }]
          : [{ label: tr("Retry"), confirm: true, action: () => answer({ kind: "retry" }) }]),
        { label: tr("Continue Without Them"), action: onProblemsSeen },
        quit,
      ];
      break;
    }
    case "safetyCopyFailed":
      title = tr("Safety Copy Not Made");
      body = (
        <Rich
          text={tr(
            "<b>SaveState could not make a copy of the files of SaveState 3, so it changed nothing.</b>\n\n{0}\n\n<b>Check that the disk has free space,</b> then click Retry.",
            escapeHtml(question.folder),
          )}
        />
      );
      buttons = [{ label: tr("Retry"), confirm: true, action: () => answer({ kind: "retry" }) }, quit];
      break;
    case "from3x": {
      const { copy, running } = question;
      title = copy ? tr("Coming from SaveState 3") : tr("SaveState 3 Is Open");
      const seen = () => answer({ kind: "from3xSeen" });
      if (!running) icon = "information";
      body = (
        <>
          {running && (
            <p>
              <Rich text={tr("<b>SaveState 3 is open: close it before you go on,</b> also from its icon near the clock.")} />
            </p>
          )}
          {copy && (
            <p>
              <Rich
                text={tr(
                  "<b>This version uses your profiles and settings of SaveState 3.</b> A copy of the old files is here:\n\n{0}",
                  escapeHtml(copy),
                )}
              />
            </p>
          )}
          <p>
            <Rich text={tr("<b>Don't use SaveState 3 together with this version:</b> each one would overwrite the changes of the other.")} />
          </p>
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
      const take = (path: string, create = false) => answer({ kind: "backupFolder", folder: path, create });
      const browse = async () => {
        const path = await pick(null);
        if (path) await take(path);
      };
      const missing = <Rich text={tr("<b>The backup folder was not found:</b>\n{0}\n\n", escapeHtml(folder))} />;
      if (elsewhere.length) {
        body = (
          <>
            {missing}
            <Rich text={tr("<b>A folder named '{0}' is on another drive. Use it?</b>", escapeHtml(baseName(folder)))} />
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
            <Rich text={tr("<b>Is its drive connected?</b> If you connect it now, this message closes by itself.")} />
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
