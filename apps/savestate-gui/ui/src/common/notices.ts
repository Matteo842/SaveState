// notices.ts — the words of the notifications and of the automatic backup
// problems. Rust sends stable codes (ss-service `error.rs`, ss-cloud
// `error.rs`); the sentences are here, in the language of the user, most of
// them the 3.x ones. The English text of the engine is never shown: it is in
// the log.

import type { Notice, OnlineSyncView, ProfileOutcome, ShortcutBackupView, ToastContent } from "../api/types";
import { errorLine, type ProblemFacts } from "./errors";
import { tr, trn } from "./i18n";

/** The cloud service as 3.x names it (`provider.name` in cloud_utils). */
export function providerName(provider: string): string {
  switch (provider) {
    case "google_drive":
      return "Google Drive";
    case "smb":
      return tr("Network Folder");
    case "ftp":
      return tr("FTP Server");
    case "webdav":
      return "WebDAV";
    case "git":
      return tr("Git Repository");
    case "romm":
      return "RomM";
    default:
      return tr("Cloud");
  }
}

/** Why something did not go to the cloud, or did not come back (3.x
 *  cloud_sync_availability.py): one plain line. */
export function cloudProblem(provider: string, code: string): string {
  switch (code) {
    case "cloudNotConfigured":
      switch (provider) {
        case "google_drive":
          return tr("Google Drive is not set up (connect once in the Cloud panel)");
        case "smb":
          return tr("SMB/network folder is not configured (Cloud panel → Configure)");
        case "ftp":
          return tr("FTP server is not configured (Cloud panel → Configure)");
        case "webdav":
          return tr("WebDAV server is not configured (Cloud panel → Configure)");
        case "git":
          return tr("Git repository is not configured (Cloud panel → Configure)");
        case "romm":
          return tr("RomM is not configured (Cloud panel → Configure)");
        default:
          return tr("Unknown cloud provider '{0}'", provider);
      }
    case "cloudNoGoogleClient":
      return tr("Google Drive is not available");
    case "cloudLoginNeeded":
      return provider === "google_drive"
        ? tr("Google Drive is not set up (connect once in the Cloud panel)")
        : tr("{0} is not connected (open the Cloud panel and connect)", providerName(provider));
    case "cloudLoginFailed":
    case "cloudLoginTimedOut":
    case "cloudLoginDenied":
    case "cloudLoginWithoutDrive":
    case "cloudAuth":
    case "cloudMissingPassword":
    case "cloudKeychain":
      return tr("{0} is not connected (open the Cloud panel and connect)", providerName(provider));
    case "cloudForbidden":
      return tr("The token is not valid or cannot read and write saves.");
    case "cloudNotLinked":
      return tr("This profile is not linked to a game in RomM.");
    case "cloudTooLarge":
      return tr("It is larger than {0} accepts.", providerName(provider));
    case "cloudConnect":
      return tr("{0} does not answer", providerName(provider));
    case "cloudCertificate":
      return tr("The security certificate of {0} is not valid", providerName(provider));
    case "cloudServer":
    case "cloudGit":
      return tr("{0} answered with an error. Try again later.", providerName(provider));
    case "cloudNotFound":
      return tr("It is not in the cloud any more.");
    case "cloudIo":
      return tr("A file of the backup folder cannot be read or written.");
    case "cloudUnsafeName":
      return tr("Its name cannot be used on this computer.");
    case "cloudDamagedDownload":
      return tr("It arrived damaged, so it was not kept. Try again.");
    case "cloudNotAvailable":
      return tr("the cloud provider is unavailable");
    default:
      return errorLine({ code });
  }
}

export function onlineSyncReason(view: OnlineSyncView): string {
  return view.code ? cloudProblem(view.provider, view.code) : "";
}

/** One line on why a profile was not backed up. */
export function backupProblem(profile: string, problem: ProblemFacts): string {
  switch (problem.code) {
    case "unknownProfile":
      return tr("Profile not found: {0}", profile);
    case "pathsMissing":
      return tr("{0}: save folder not found.", profile);
    case "backupFolderMissing":
      return tr("{0}: backup folder not found.", profile);
    case "noFiles":
      return tr("{0}: no save files found.", profile);
    default:
      return `${profile}: ${errorLine(problem)}`;
  }
}

/** Names in the text of a notification: a few, then how many more. */
const NAMES_SHOWN = 5;

/** Save folders that disappeared: which profiles, and what happens now. */
export function missingSaves(notice: Extract<Notice, { kind: "savesMissing" }>): string {
  const names = notice.profiles.map((profile) => profile.name);
  const more = names.length - NAMES_SHOWN;
  const list =
    more > 0 ? tr("{0} and {1} more", names.slice(0, NAMES_SHOWN).join(", "), more) : names.join(", ");
  const [first] = notice.profiles;
  let what: string;
  if (first && names.length === 1) {
    if (notice.driveAway) what = tr("{0}: the drive with its saves has not been connected for a week.", first.name);
    else if (first.partly) what = tr("{0}: not all of its save folders were found.", first.name);
    else what = tr("{0}: save folder not found.", first.name);
  } else {
    what = notice.driveAway
      ? tr("The drive with the saves of these profiles has not been connected for a week: {0}.", list)
      : tr("The save folders of these profiles were not found: {0}.", list);
  }
  return `${what}\n${tr("Automatic backup waits until the saves are back. The backups already made stay.")}`;
}

/** "Alpha · 3 of 5 backups kept" (3.x gui_handlers.py `_backup_summary`). */
export function keptLine(profile: string, kept: number | null, maxBackups: number | null): string {
  if (kept === null || kept < 1) return tr("Backup completed for '{0}'.", profile);
  const count =
    maxBackups !== null && kept <= maxBackups
      ? tr("{0} of {1} backups kept", kept, maxBackups)
      : trn("{0} backup kept", "{0} backups kept", kept);
  return `${profile} · ${count}`;
}

export interface NoticeText {
  /** The mark: done, failed, or none (plain information). */
  ok: boolean | null;
  title: string;
  message: string;
}

/** The result of a desktop shortcut or launcher script. */
function shortcutText(result: ShortcutBackupView): NoticeText {
  const name = result.profile ?? result.requested;
  const failed = (message: string): NoticeText => ({ ok: false, title: tr("Backup Error"), message });
  const done = (message: string): NoticeText => ({ ok: true, title: tr("Backup Complete"), message });
  if (result.error) return failed(backupProblem(name, result.error));
  const results = result.report?.results ?? [];
  const [first] = results;
  if (!first) return result.ok ? done(tr("Backup completed for '{0}'.", name)) : failed(name);
  if (results.length === 1 && first.profile === name) {
    return first.status === "done"
      ? done(keptLine(name, first.kept, first.maxBackups))
      : failed(backupProblem(name, first));
  }
  const good = results.filter((outcome) => outcome.status === "done").length;
  if (good === results.length) {
    return done(
      tr("Group backup completed successfully!\n\n{0}: {1}/{2} profiles backed up.", name, good, results.length),
    );
  }
  const bad = results.filter((outcome) => outcome.status !== "done").map((outcome) => outcome.profile);
  return failed(
    tr("Group backup completed with errors.\n\n{0}: {1}/{2} succeeded.\nFailed: {3}", name, good, results.length, bad.join(", ")),
  );
}

/** The title and the message of a notification. */
export function noticeText({ notice }: Pick<ToastContent, "notice">): NoticeText {
  switch (notice.kind) {
    case "message":
      return { ok: notice.ok, title: notice.title, message: notice.message };
    case "autoBackup":
      return notice.error
        ? { ok: false, title: tr("Automatic Backup Failed"), message: backupProblem(notice.profile, notice.error) }
        : {
            ok: true,
            title: tr("Automatic Backup Complete"),
            message: keptLine(notice.profile, notice.kept, notice.maxBackups),
          };
    case "savesMissing":
      return {
        ok: false,
        title: tr(notice.driveAway ? "Save Drive Not Connected" : "Save Folder Not Found"),
        message: missingSaves(notice),
      };
    case "uploadFailed":
      return {
        ok: false,
        title: notice.profile,
        message: tr(
          "Backup saved locally, but NOT uploaded to cloud:\n{0}",
          cloudProblem(notice.provider, notice.error.code),
        ),
      };
    case "sync":
      return notice.error
        ? {
            ok: false,
            title: tr("Automatic Sync"),
            message: tr(
              "The backups were not sent to {0}:\n{1}",
              providerName(notice.provider),
              cloudProblem(notice.provider, notice.error.code),
            ),
          }
        : {
            ok: true,
            title: tr("Periodic Sync Complete"),
            message: tr("Backups sent to {0}: {1}", providerName(notice.provider), notice.uploaded),
          };
    case "shortcut":
      return shortcutText(notice.result);
  }
}

/** The last line of an automatic backup that goes to the cloud. */
export function cloudText(cloud: NonNullable<ToastContent["cloud"]>): string {
  const name = providerName(cloud.provider);
  switch (cloud.state) {
    case "uploading":
      return tr("Uploading to {0}...", name);
    case "synced":
      return tr("Synced to {0}", name);
    case "failed":
      return tr("Not synced to {0}", name);
  }
}

/** Why some profiles are left out of a restore of several, a line for each reason. */
export function skippedTexts(skipped: ProfileOutcome[]): string[] {
  const names = (wanted: (code: string | null) => boolean) =>
    skipped
      .filter((outcome) => wanted(outcome.code))
      .map((outcome) => outcome.profile)
      .join(", ");
  const lines: string[] = [];
  const noBackup = names((code) => code === "noBackup");
  if (noBackup) lines.push(tr("Skipped (no backups): {0}\n", noBackup).trim());
  const running = names((code) => code === "xemuRunning");
  if (running) lines.push(tr("Skipped (xemu is open, close it first): {0}", running));
  const other = names((code) => code !== "noBackup" && code !== "xemuRunning");
  if (other) lines.push(tr("Skipped (cannot be restored now, see the log): {0}", other));
  return lines;
}
