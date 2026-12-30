// cloudMessages.ts — the sentences of the Cloud panel. Rust sends stable
// codes (ss-cloud `error.rs`, `link.rs`, `google/login.rs`); the words are
// here, most of them the 3.x ones, with the words that matter in bold
// (`plainText` takes the bold away). The English text of a code is never
// shown: it is in the log.

import type {
  CloudDeleteView,
  CloudFailure,
  CloudSyncView,
  ErrorView,
  LoginPages,
  ProviderId,
} from "../api/types";
import { errorHtml } from "../common/errors";
import { escapeHtml, plainText } from "../common/format";
import { tr } from "../common/i18n";
import { cloudProblem, providerName } from "../common/notices";

/** How long the service waits for the browser (src/cloud.rs LOGIN_TIMEOUT). */
const LOGIN_MINUTES = 5;

/** The connection is gone, or never was: the panel goes to "Not Connected". */
const LOST_CODES = new Set([
  "cloudNotConfigured",
  "cloudNotAvailable",
  "cloudNoGoogleClient",
  "cloudLoginNeeded",
  "cloudLoginFailed",
  "cloudConnect",
  "cloudAuth",
  "cloudCertificate",
  "cloudMissingPassword",
  "cloudKeychain",
]);

export function connectionLost(code: string): boolean {
  return LOST_CODES.has(code);
}

/** The same for a new game in RomM: it needs more permissions. */
export function rommCreateError(error: ErrorView, newConsole: boolean): string {
  if (error.code === "invalidValue") return tr("<b>This name cannot be used:</b> it needs at least a letter or a number.");
  if (error.code !== "cloudForbidden") return cloudError("romm", error);
  return tr(
    "<b>The token cannot add games.</b> In RomM it also needs the permissions {0}. With {1}, for administrators only, SaveState starts the scan too.",
    ["platforms.read", ...(newConsole ? ["platforms.write"] : []), "roms.write"].join(", "),
    "tasks.run",
  );
}

/** What went wrong with a service, and what to do. */
export function cloudError(provider: ProviderId, error: ErrorView): string {
  const name = providerName(provider);
  switch (error.code) {
    case "cloudNoGoogleClient":
      return tr("<b>This copy of SaveState cannot use Google Drive:</b> it was built without the Google client. The other services work.");
    case "cloudLoginNeeded":
    case "cloudLoginFailed":
      return provider === "google_drive"
        ? tr("<b>Google asks you to sign in again.</b> Press \"Connect to Google Drive\".")
        : tr("<b>{0} did not accept the sign-in.</b> Check username and password.", name);
    case "cloudLoginTimedOut":
      return tr("<b>The sign-in was not completed in time.</b> Connect again and finish it in the browser within {0} minutes.", LOGIN_MINUTES);
    case "cloudLoginDenied":
      return tr("<b>Google did not authorize SaveState.</b> Try connecting again.");
    case "cloudLoginWithoutDrive":
      return tr("<b>SaveState did not get the permission to use Google Drive.</b> Connect again and leave the Google Drive box ticked on the Google page.");
    case "cloudConnect":
      return tr("<b>{0} does not answer.</b> Check the address, and that the server is on and reachable from this computer.", name);
    case "cloudAuth":
      return provider === "romm"
        ? tr("<b>RomM did not accept the token.</b> It may be wrong, expired or deleted: create a new one in RomM.")
        : tr("<b>Username or password is wrong.</b>");
    case "cloudForbidden":
      return tr(
        "<b>The token is not valid or cannot read and write saves.</b> In RomM it needs the permissions {0} and {1}.",
        "assets.read, assets.write",
        "roms.read",
      );
    case "cloudNotLinked":
      return tr("<b>This profile is not linked to a game in RomM,</b> so its backups have no place there.");
    case "cloudTooLarge":
      return tr("<b>The backup is too large for {0}.</b> The limit is set on the server.", name);
    case "cloudMissingPassword":
      return provider === "romm"
        ? tr("<b>The token is missing:</b> type it in the configuration window.")
        : tr("<b>The password is missing:</b> type it in the configuration window.");
    case "cloudCertificate":
      return tr("<b>The security certificate of the server is not valid.</b> If it is your own server with a certificate made by you, turn off the certificate check in the configuration window.");
    case "cloudKeychain":
      return tr("<b>The password store of the system does not answer,</b> so the password cannot be read or saved.");
    case "cloudServer":
    case "cloudGit":
      return tr("<b>{0} answered with an error.</b> Try again later.", name);
    case "cloudIo":
      return tr("<b>A file of the backup folder cannot be read or written.</b> The disk may be full or disconnected.");
    case "cloudNotConfigured":
    case "cloudNotAvailable":
    case "cloudNotFound":
    case "cloudUnsafeName":
    case "cloudDamagedDownload":
      return `<b>${cloudProblem(provider, error.code)}</b>`;
    default:
      return errorHtml(error);
  }
}

/** Why a folder was not linked (3.x profile_linking.py). */
export function linkError(error: ErrorView): string {
  const [first, second] = error.details.map(escapeHtml);
  switch (error.code) {
    case "linkEmptyName":
      return errorHtml({ code: "profileNameEmpty" });
    case "linkNameTaken":
      return tr("<b>A profile with this name already exists.</b> Choose it from the list instead.");
    case "linkUnknownProfile":
      return errorHtml({ code: "unknownProfile" });
    case "linkOutsideBackupFolder":
      return tr("<b>This folder is outside the backup folder.</b>");
    case "linkNoBackups":
      return tr("<b>There is no backup of this game on this computer.</b> Download one first.");
    case "linkFolderInUse":
      return tr("<b>These backups already belong to the profile '{0}'.</b>", first);
    case "linkGroup":
      return tr("<b>A group cannot be linked to a backup folder.</b>");
    case "linkOldFolderHasBackups":
      return tr(
        "<b>'{0}' already has other backups</b> in '{1}'. Move or merge them before linking this folder. Nothing was changed.",
        first,
        second,
      );
    case "linkInvalidSavePath":
      return tr("<b>This save path cannot be used.</b> Choose a file or folder that exists, outside the backup folder.");
    case "linkNoSavePath":
      return tr("<b>This profile has no save path that exists.</b> Correct it in \"Edit Profile\" first.");
    case "linkEmulatorProfile":
      return tr("<b>An emulator profile finds its saves by itself:</b> its save path cannot be changed here.");
    default:
      return errorHtml(error);
  }
}

/** Why a pasted address is not the answer of Google. */
export function pasteError(error: ErrorView): string {
  switch (error.code) {
    case "pasteNotLoopback":
      return tr("Paste the complete localhost URL shown in the browser address bar.");
    case "pasteNoAnswer":
      return tr("The URL does not contain a Google authorization result.");
    case "pasteOtherAttempt":
      return tr("The URL belongs to a different authorization attempt.");
    case "pasteNotWaiting":
      return tr("No Google authorization is currently waiting for a callback.");
    default:
      return plainText(errorHtml(error));
  }
}

/** The words of the browser pages, in the language of the page. */
export function loginPages(): LoginPages {
  return {
    pending: {
      title: tr("Authorization Pending"),
      text: tr("This is the SaveState authorization endpoint. Return to the Google sign-in page."),
    },
    rejected: {
      title: tr("Authorization Rejected"),
      text: tr("The authorization state was invalid. Return to SaveState and try again."),
    },
    cancelled: {
      title: tr("Authorization Cancelled"),
      text: tr("Google did not authorize SaveState. You can close this window."),
    },
    successful: {
      title: tr("Authorization Successful"),
      text: tr("You can close this window and return to SaveState."),
    },
  };
}

export interface TransferMessage {
  ok: boolean;
  title: string;
  /** With <b> and <br>; names are escaped. */
  text: string;
  /** Needs a message box: something failed, or the user has something to do.
   *  Otherwise the status line and the notification are enough. */
  box: boolean;
}

/** At most this many failed files are listed. */
const LISTED = 8;

const folderOf = (place: string) => place.split("/")[0];

function failureList(provider: string, failed: CloudFailure[]): string {
  const lines = failed.slice(0, LISTED).map((one) => `• ${escapeHtml(one.file ?? one.folder)}: ${cloudProblem(provider, one.code)}`);
  const more = failed.length > LISTED ? tr("\n... and {0} more", failed.length - LISTED) : "";
  return `${lines.join("\n")}${more}`;
}

function cancelledMessage(files: number): TransferMessage {
  return {
    ok: false,
    title: tr("Operation cancelled"),
    text: tr("The operation was stopped. Files already transferred: {0}.", files),
    box: false,
  };
}

/** The result of an upload of `folders` backup folders. */
export function uploadMessage(provider: string, view: CloudSyncView, folders: number): TransferMessage {
  if (view.cancelled) return cancelledMessage(view.uploaded.length);
  const uploaded = new Set(view.uploaded.map(folderOf));
  const failed = new Set(view.failed.map((one) => one.folder));
  const overLimit = view.skipped.filter(([, reason]) => reason === "storageLimit").length;
  const complete = new Set([...uploaded].filter((folder) => !failed.has(folder)));
  let title: string;
  let text: string;
  if (uploaded.size === 0 && failed.size === 0 && overLimit === 0) {
    title = tr("No Upload Needed");
    text = tr("No changes uploaded. {0} profile(s) had newer or identical backups in the cloud.", folders);
  } else if (complete.size === folders && overLimit === 0) {
    title = tr("Upload Complete");
    text = tr("Successfully uploaded {0} of {1} backups.", complete.size, folders);
  } else {
    title = tr("Upload Complete (Partial)");
    const same = Math.max(0, folders - new Set([...uploaded, ...failed]).size);
    text = tr("Uploaded changes for {0} of {1} profile(s). {2} up-to-date (cloud newer or identical).", uploaded.size, folders, same);
  }
  text += tr("\nFiles: {0} uploaded, {1} skipped.", view.uploaded.length, view.unchanged + view.skipped.length);
  if (overLimit) {
    text += `\n\n${tr("<b>{0} file(s) not uploaded: the storage limit is reached.</b> You can raise it in the cloud settings.", overLimit)}`;
  }
  if (view.failed.length) {
    text += `\n\n${tr("<b>{0} file(s) not uploaded:</b>", view.failed.length)}\n${failureList(provider, view.failed)}`;
  }
  const ok = view.failed.length === 0 && overLimit === 0;
  return { ok, title, text, box: !ok };
}

/** The result of a download; `linked` and `pending` count the folders that
 *  got a profile and those that still need one. */
export function downloadMessage(provider: string, view: CloudSyncView, linked: number, pending: number): TransferMessage {
  const setup =
    (linked ? tr("\n{0} profile(s) linked to this device.", linked) : "") +
    (pending
      ? tr("\n<b>{0} backup folder(s) still need a profile.</b> Double-click a \"Needs setup\" row.", pending)
      : "");
  if (view.cancelled) {
    const message = cancelledMessage(view.downloaded.length);
    return { ...message, text: message.text + setup, box: pending > 0 };
  }
  const skipped = view.unchanged + view.skipped.length;
  let title = tr("Download Complete");
  let text: string;
  if (view.downloaded.length === 0 && view.failed.length === 0) {
    title = tr("No Download Needed");
    text = tr("No files needed to be downloaded. Local files are identical to cloud versions (MD5 match) or newer.");
  } else {
    text = tr("Downloaded {0} file(s).", view.downloaded.length);
    if (skipped) text += tr(" Skipped {0} file(s) (already up-to-date).", skipped);
  }
  if (view.failed.length) {
    text += `\n\n${tr("<b>{0} file(s) not downloaded:</b>", view.failed.length)}\n${failureList(provider, view.failed)}`;
  }
  const ok = view.failed.length === 0;
  return { ok, title, text: text + setup, box: !ok || pending > 0 };
}

/** The result of deleting `folders` folders from the cloud. */
export function deleteMessage(provider: string, view: CloudDeleteView, folders: number): TransferMessage {
  if (view.cancelled) {
    return {
      ok: false,
      title: tr("Operation cancelled"),
      text: tr("Successfully deleted {0} of {1} backups from cloud.", view.deleted.length, folders),
      box: false,
    };
  }
  let text = tr("Successfully deleted {0} of {1} backups from cloud.", view.deleted.length, folders);
  if (view.failed.length) {
    text += `\n\n${tr("<b>{0} not deleted from the cloud:</b>", view.failed.length)}\n${failureList(provider, view.failed)}`;
  }
  const ok = view.failed.length === 0;
  return { ok, title: tr("Deletion Complete"), text, box: !ok };
}
