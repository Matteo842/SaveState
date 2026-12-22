// UpdateDialog.tsx — "SaveState Update" (3.x dialogs/update_dialog.py). It
// only shows the state of src/updates.rs: closing it does not stop a
// download.
//
// Differences from 3.x: "Skip this version" is saved at once (3.x needed a
// click on "Download update", which then downloaded nothing); an
// installation that cannot update itself still shows the notes of the new
// version, with the command or the reason; a wrong download is said in
// plain words.

import { useEffect, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type ErrorView, type UpdateState } from "../api/types";
import { tr } from "../common/i18n";
import { percent, progressText, updateDetail, updateProblem } from "../common/updates";
import { Dialog } from "./Dialog";
import { ReleaseNotes } from "./ReleaseNotes";

const RELEASES = "https://github.com/Matteo842/SaveState/releases/latest";

/** How often to look if the backup that stopped the installation has ended. */
const BUSY_CHECK_MS = 1000;

interface Props {
  service: Service;
  update: UpdateState;
  onClose: () => void;
}

interface Look {
  title: string;
  /** Instead of the release notes. */
  text?: string;
  /** The English detail under the text. */
  detail?: string;
  button?: { label: string; action: () => Promise<void>; disabled?: boolean };
}

export function UpdateDialog({ service, update, onClose }: Props) {
  const [problem, setProblem] = useState<ErrorView | null>(null);
  const { release } = update;
  const name = release?.releaseName || release?.latest || "";
  const install = release?.install;
  const mustDoByHand = update.state === "available" && install && !install.canInstall;

  const run = async (action: () => Promise<void>) => {
    setProblem(null);
    try {
      await action();
    } catch (error) {
      setProblem(asErrorView(error));
    }
  };
  // "Wait until it ends": the message goes when it has ended.
  const waiting = problem?.code === "busy";
  useEffect(() => {
    if (!waiting) return;
    const timer = setInterval(() => {
      service.isBusy().then(
        (busy) => busy || setProblem((now) => (now?.code === "busy" ? null : now)),
        () => {},
      );
    }, BUSY_CHECK_MS);
    return () => clearInterval(timer);
  }, [waiting, service]);
  const openPage = () => service.openWebPage(release?.releaseUrl || RELEASES);

  const look = (): Look => {
    switch (update.state) {
      case "checking":
        return {
          title: tr("Checking for updates..."),
          text: tr("Contacting GitHub, please wait..."),
          button: { label: tr("Checking..."), action: async () => {}, disabled: true },
        };
      case "upToDate":
        return {
          title: tr("You're up to date"),
          text: tr("SaveState is running the latest released version."),
          button: { label: tr("Check again"), action: service.checkForUpdate },
        };
      case "available":
        return {
          title: tr("Update available: {0}", name),
          button: mustDoByHand
            ? undefined
            : { label: tr("Download update"), action: service.downloadUpdate, disabled: release?.skipped },
        };
      case "downloading":
        return { title: tr("Downloading: {0}", name), button: { label: tr("Cancel"), action: service.cancelUpdate } };
      case "downloaded":
        return { title: tr("Ready to install"), button: { label: tr("Install and restart"), action: service.installUpdate } };
      case "installing":
        return { title: tr("Installing the update...") };
      case "failed":
        return {
          title: tr("Update error"),
          text: updateProblem(update.error.code),
          detail: updateDetail(update.error),
          button: { label: tr("Retry"), action: service.checkForUpdate },
        };
      default:
        return {
          title: tr("Check for updates"),
          text: tr("Click 'Check for updates' to contact GitHub and look for a new release."),
          button: { label: tr("Check for updates"), action: service.checkForUpdate },
        };
    }
  };
  const { title, text, detail, button } = look();
  const done = update.state === "downloading" ? percent(update.done, update.total) : 100;
  const installing = update.state === "installing";

  return (
    <Dialog title={tr("SaveState Update")} onClose={() => !installing && onClose()} width={560} className="update-dialog">
      <div className="update-title">{title}</div>
      {release && (
        <div className="update-version">
          {tr("Current: {0}", release.current)}
          {tr("   →   Latest: {0}", release.latest)}
        </div>
      )}
      <div className="update-notes" tabIndex={0} data-pad-scroll>
        {text !== undefined ? (
          <div className="update-text">{text}</div>
        ) : release?.notes?.trim() ? (
          <ReleaseNotes notes={release.notes} onOpen={(url) => void run(() => service.openWebPage(url))} />
        ) : (
          tr("(No release notes provided.)")
        )}
        {detail && <div className="update-detail">{detail}</div>}
      </div>
      {(update.state === "downloading" || update.state === "downloaded") && (
        <div className={`update-progress ${done === null ? "unknown" : ""}`} role="progressbar" aria-valuenow={done ?? undefined}>
          <span className="update-progress-bar" style={{ width: `${done ?? 100}%` }} />
          <span className="update-progress-text">
            {update.state === "downloading" ? progressText(update.done, update.total) : tr("Downloaded - ready to install")}
          </span>
        </div>
      )}
      {update.state === "downloaded" && !problem && (
        <div className="update-status">{tr("SaveState will close and relaunch itself automatically.")}</div>
      )}
      {installing && <div className="update-status">{tr("The new version is starting. This window closes by itself.")}</div>}
      {mustDoByHand && (
        <div className="update-status">
          {updateProblem(install.problemCode ?? "")}
          {install.managerCommand ? <code className="update-command">{install.managerCommand}</code> : null}
        </div>
      )}
      {problem && (
        <div className="update-status problem" role="alert">
          {updateProblem(problem.code)}
          {updateDetail(problem) && <div className="update-detail">{updateDetail(problem)}</div>}
        </div>
      )}
      {update.state === "available" && release && (
        <label className="check-row">
          <input
            type="checkbox"
            checked={release.skipped}
            onChange={(event) => void run(() => service.skipUpdate(event.target.checked))}
          />
          {tr("Skip this version")}
        </label>
      )}
      <div className="dialog-buttons">
        <button type="button" onClick={() => void run(openPage)}>
          {tr("View on GitHub")}
        </button>
        <span className="update-stretch" />
        {button && (
          <button
            type="button"
            className={update.state === "downloading" ? undefined : "save-button"}
            disabled={button.disabled}
            onClick={() => void run(button.action)}
          >
            {button.label}
          </button>
        )}
        <button type="button" onClick={onClose} disabled={installing}>
          {tr("Close")}
        </button>
      </div>
    </Dialog>
  );
}
