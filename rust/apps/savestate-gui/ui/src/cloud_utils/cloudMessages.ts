// cloudMessages.ts — the sentences of the Cloud panel. Rust sends stable
// codes (ss-cloud `error.rs`, `link.rs`, `google/login.rs`); the words are
// here, most of them the 3.x ones. A code without a sentence shows the
// English text it came with.

import type {
  CloudDeleteView,
  CloudFailure,
  CloudSyncView,
  ErrorView,
  LoginPages,
  ProviderId,
} from "../api/types";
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

/** What went wrong with a service, and what to do. */
export function cloudError(provider: ProviderId, error: ErrorView): string {
  const name = providerName(provider);
  switch (error.code) {
    case "busy":
      return tr("Please wait for the current operation to complete before starting a new one.");
    case "cloudNotConfigured":
      return cloudProblem(provider, error.code, error.message);
    case "cloudNoGoogleClient":
      return tr("This copy of SaveState was built without the Google client, so it cannot use Google Drive. The other services work.");
    case "cloudLoginNeeded":
    case "cloudLoginFailed":
      return provider === "google_drive"
        ? tr("Google asks you to sign in again. Press \"Connect to Google Drive\".")
        : error.message;
    case "cloudLoginTimedOut":
      return tr(
        "Authentication timed out or was cancelled.\n\nTry connecting again and complete the browser authorization within {0} minutes.",
        LOGIN_MINUTES,
      );
    case "cloudLoginDenied":
      return tr("Google authorization was not completed. Please try connecting again.");
    case "cloudLoginWithoutDrive":
      return tr("SaveState did not get the permission to use Google Drive. Connect again and leave the Google Drive box ticked on the Google page.");
    case "cloudConnect":
      return `${tr("{0} does not answer. Check the address, and that the server is on and reachable from this computer.", name)}\n\n${error.message}`;
    case "cloudAuth":
      return tr("Authentication failed. Check username and password.");
    case "cloudMissingPassword":
      return tr("The password is missing: type it in the configuration window.");
    case "cloudCertificate":
      return `${tr("The security certificate of the server is not valid. If it is your own server with a certificate made by you, untick the certificate check in the configuration window.")}\n\n${error.message}`;
    case "cloudKeychain":
      return tr("The password store of the system does not answer:\n{0}", error.message);
    default:
      return error.message;
  }
}

/** Why a folder was not linked (3.x profile_linking.py). */
export function linkError(error: ErrorView): string {
  const [first, second] = error.details;
  switch (error.code) {
    case "linkEmptyName":
      return tr("Enter a profile name.");
    case "linkNameTaken":
      return tr("A profile with this name already exists. Select it from the list instead.");
    case "linkOutsideBackupFolder":
      return tr("The selected backup folder is outside the backup directory.");
    case "linkNoBackups":
      return tr("Download a backup for this game before linking it.");
    case "linkFolderInUse":
      return tr("This backup folder is already linked to '{0}'.", first);
    case "linkGroup":
      return tr("A group cannot be linked to one backup folder.");
    case "linkOldFolderHasBackups":
      return tr(
        "'{0}' already has backups in '{1}'. Move or merge those backups before linking this folder. Nothing was changed.",
        first,
        second,
      );
    case "linkInvalidSavePath":
      return tr("Choose existing local save files or folders outside the backup directory.");
    case "linkNoSavePath":
      return tr("This profile has no valid local Save Path. Edit its path before linking.");
    default:
      return error.message;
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
      return error.message;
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
  text: string;
}

/** At most this many failed files are listed. */
const LISTED = 8;

const folderOf = (place: string) => place.split("/")[0];

function failureList(failed: CloudFailure[]): string {
  const lines = failed.slice(0, LISTED).map((one) => `• ${one.file ?? one.folder}: ${one.message}`);
  const more = failed.length > LISTED ? tr("\n... and {0} more", failed.length - LISTED) : "";
  return `${lines.join("\n")}${more}`;
}

function cancelledMessage(files: number): TransferMessage {
  return {
    ok: false,
    title: tr("Operation cancelled"),
    text: tr("The operation was stopped. Files already transferred: {0}.", files),
  };
}

/** The result of an upload of `folders` backup folders. */
export function uploadMessage(view: CloudSyncView, folders: number): TransferMessage {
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
  if (overLimit) text += `\n\n${tr("{0} file(s) not uploaded: the storage limit of the cloud settings is reached.", overLimit)}`;
  if (view.failed.length) text += `\n\n${tr("Not uploaded:")}\n${failureList(view.failed)}`;
  return { ok: view.failed.length === 0 && overLimit === 0, title, text };
}

/** The result of a download; `linked` and `pending` count the folders that
 *  got a profile and those that still need one. */
export function downloadMessage(view: CloudSyncView, linked: number, pending: number): TransferMessage {
  const setup =
    (linked ? tr("\n{0} profile(s) linked to this device.", linked) : "") +
    (pending
      ? tr("\n{0} backup folder(s) still need setup. Double-click a 'Needs setup' row to resume.", pending)
      : "");
  if (view.cancelled) {
    const message = cancelledMessage(view.downloaded.length);
    return { ...message, text: message.text + setup };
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
    text += `${tr("\n\nWarning: {0} file(s) failed to download or verify.", view.failed.length)}\n${failureList(view.failed)}`;
  }
  return { ok: view.failed.length === 0, title, text: text + setup };
}

/** The result of deleting `folders` folders from the cloud. */
export function deleteMessage(view: CloudDeleteView, folders: number): TransferMessage {
  if (view.cancelled) {
    return {
      ok: false,
      title: tr("Operation cancelled"),
      text: tr("Successfully deleted {0} of {1} backups from cloud.", view.deleted.length, folders),
    };
  }
  let text = tr("Successfully deleted {0} of {1} backups from cloud.", view.deleted.length, folders);
  if (view.failed.length) text += `\n\n${failureList(view.failed)}`;
  return { ok: view.failed.length === 0, title: tr("Deletion Complete"), text };
}
