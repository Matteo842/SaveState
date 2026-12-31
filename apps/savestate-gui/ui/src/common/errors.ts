// errors.ts — what the user reads when something fails. Rust sends a stable
// code (ss-service `error.rs`), the paths and the sizes in bytes; the words
// are here. The English message of the engine is for the log only.
//
// The bold words alone tell the problem. `errorHtml` is for the message
// boxes, `errorLine` (no bold) for the notifications, `errorShort` (only the
// bold words) for the status line, which has one line.
// errors.test.ts reads the codes from the Rust sources and fails when one
// has no text here. The texts of the cloud are in cloudMessages.ts, the ones
// of the updates in updates.ts.

import type { OutcomeNote, ProfileOutcome } from "../api/types";
import { escapeHtml, plainText, sizeText } from "./format";
import { tr, trn } from "./i18n";

/** What the words are made from: an `ErrorView`, a `ProfileOutcome`, a `Problem`. */
export interface ProblemFacts {
  code: string | null;
  details?: string[];
  sizes?: number[];
}

/** For a code without its own words: the log has the rest. */
export function unknownProblem(): string {
  return tr("<b>Something unexpected went wrong.</b> Try again. The log says what happened.");
}

/** The words of a code; paths in `details` are not repeated in them. */
export function errorHtml(problem: ProblemFacts): string {
  const [first = ""] = (problem.details ?? []).map(escapeHtml);
  const [size, otherSize] = problem.sizes ?? [];
  switch (problem.code) {
    case "busy":
      return tr("<b>A backup, a restore or a cloud transfer is running.</b> Wait for it to finish, then try again.");
    case "cancelled":
      return tr("<b>The operation was stopped.</b>");

    // The themes of the user
    case "themeTooBig":
    case "notATheme":
      return tr("<b>This is not a theme of SaveState.</b>");
    case "themeTooMany":
      return tr("<b>There are too many themes.</b> Delete one you do not use, then try again.");

    // The profile and its saves
    case "unknownProfile":
      return tr("<b>This profile does not exist any more.</b>");
    case "pathsMissing":
    case "folderNotFound":
    case "path":
      return tr("<b>The save folder was not found.</b> The game may have been removed, or its drive is not connected.");
    case "unreadable":
      return tr("<b>Some save files cannot be read.</b> Close the game, then try again.");
    case "noFiles":
      return tr("<b>There are no save files to back up.</b>");
    case "badFileName":
      return tr("<b>A save file has a name that a backup cannot hold.</b> Rename it, then try again.");
    case "tooBig":
      return size === undefined || otherSize === undefined
        ? tr("<b>The saves are larger than the size limit.</b> You can raise the limit in the settings.")
        : tr(
            "<b>The saves take {0}, but the limit is {1}.</b> You can raise the limit in the settings.",
            sizeText(size),
            sizeText(otherSize),
          );
    case "notEnoughSpace":
      return size === undefined || otherSize === undefined
        ? tr("<b>There is not enough free space</b> on the disk of the backups.")
        : tr(
            "<b>There is not enough free space</b> on the disk of the backups: <b>{0} needed, {1} free</b>.",
            sizeText(size),
            sizeText(otherSize),
          );
    case "spaceUnknown":
      return tr("<b>The free space on the disk of the backups cannot be read.</b> Check that the disk is connected.");
    case "handlerMissing":
      return tr("<b>This version of SaveState cannot use this emulator profile.</b>");
    case "pathInsideBackup":
    case "insideBackupFolder":
      return tr("<b>The save folder is inside the backup folder,</b> so the backups would copy themselves. Choose the folder where the game keeps its saves.");
    case "containsBackupFolder":
      return tr("<b>The backup folder is inside the save folder,</b> so the backups would copy themselves. Choose another backup folder in the settings.");

    // Backups
    case "plan":
    case "backupFolder":
    case "backupFolderMissing":
      return tr("<b>The backup folder cannot be used.</b> Check that its drive is connected, or choose another folder in the settings.");
    case "archive":
      return tr("<b>The backup could not be written.</b> The disk may be full or disconnected. The backups already made are safe.");
    case "list":
      return tr("<b>The backups cannot be read.</b> Check that the drive of the backup folder is connected.");
    case "noBackup":
      return tr("<b>There are no backups yet.</b>");
    case "notABackup":
      return tr("<b>This file is not a backup of this profile.</b>");
    case "lockedBackup":
      return tr("<b>This backup is locked.</b> Unlock it, then try again.");

    // Restore
    case "restore":
      return tr("<b>A file could not be read or written, so nothing was restored.</b> The saves are as they were.");
    case "savesInUse":
      return tr("<b>The saves are in use, so nothing was restored.</b> Close the game, then try again.");
    case "restoreNotUndone":
      return tr("<b>The restore stopped halfway: some saves may be missing.</b> Close the game, then restore the backup again.");
    case "backupDamaged":
      return tr("<b>This backup is damaged and cannot be restored.</b> The saves are as they were. Choose another backup.");
    case "backupMismatch":
      return tr("<b>This backup holds other saves than the ones of this profile.</b> The saves are as they were.");
    case "restorePaths":
      return tr("<b>The save paths of this profile cannot be restored.</b> Check them in \"Edit Profile\".");
    case "looseNoPlace":
      return tr(
        "<b>This ZIP does not say where its saves go.</b> Select its profile, click {0}, then \"{1}\".",
        tr("Restore"),
        tr("  Load from ZIP...").trim(),
      );
    case "looseOtherSystem":
      return tr(
        "<b>This ZIP was made on another system,</b> where the folders are different. Create a profile with the folder of the saves on this computer, select it, click {0}, then \"{1}\".",
        tr("Restore"),
        tr("  Load from ZIP...").trim(),
      );
    case "looseEmulator":
      return tr(
        "<b>This ZIP holds the saves of an emulator: it needs its profile.</b> Select the profile, click {0}, then \"{1}\".",
        tr("Restore"),
        tr("  Load from ZIP...").trim(),
      );

    // Emulators
    case "card":
      return tr("<b>The memory card of the emulator cannot be used:</b> it may be damaged.");
    case "cardFull":
      return tr("<b>The memory card of the emulator is full.</b> Delete a save from it, then try again.");
    case "cardNoSave":
      return tr("<b>This save is not on the memory card any more.</b>");
    case "xemuRunning":
      return tr("<b>xemu is open.</b> Close it, then try again.");
    case "xemu":
      return tr("<b>The disk of xemu cannot be used.</b> It may be open in another program, read-only or damaged.");
    case "xemuNotUndone":
      return tr("<b>Do not open xemu: the restore stopped halfway and its disk may be damaged.</b> Restore a backup again first.");
    case "ymir":
      return tr("<b>The backup memory of Ymir cannot be used.</b> It may be damaged or full, or this save is not in it.");

    // New Profile, Edit Profile
    case "profileExists":
      return first
        ? tr("<b>A profile named '{0}' already exists.</b> Choose another name.", first)
        : tr("<b>A profile with this name already exists.</b> Choose another name.");
    case "profileNameEmpty":
      return tr("<b>The name is empty.</b> Write a name for the profile.");
    case "invalidProfileName":
      return tr("<b>This name cannot be used.</b> Use letters, numbers, spaces, dashes or underscores.");
    case "pathEmpty":
      return tr("<b>The path is empty.</b> Choose a folder.");
    case "pathIsRoot":
      return tr("<b>A whole drive cannot be used.</b> Choose a folder inside it.");
    case "pathNotFound":
      return tr("<b>This path does not exist.</b>");
    case "noGameProcess":
      return tr("<b>Choose the program of the game</b> for the automatic backup: write its name or pick it from the list.");
    case "icon":
      return tr("<b>This file has no picture for the icon.</b> Choose another file.");

    // Groups
    case "isAGroup":
      return tr("<b>This is a group:</b> it has no saves of its own.");
    case "notAGroup":
      return tr("<b>This is not a group.</b>");
    case "nestedGroup":
      return tr("<b>A group cannot be inside another group.</b>");
    case "alreadyInGroup":
      return tr("<b>This profile is already in another group.</b>");
    case "emptyGroup":
    case "groupWithoutMembers":
      return tr("<b>The group has no profiles.</b> Choose at least one.");

    // Find Games
    case "saveList":
      return tr("<b>The list was not downloaded.</b> Check the internet connection, then try again.");

    // Steam
    case "steamGameNotInstalled":
      return tr("<b>This Steam game is not installed.</b>");

    // Configuration
    case "location":
      return tr("<b>SaveState cannot find the folder of its settings.</b> Check that its drive is connected, then open SaveState again.");
    case "store":
    case "cloudSettings":
    case "config":
      return tr("<b>SaveState cannot read or save its settings.</b> The disk may be full, or another program is using the files.");
    case "io":
      return tr("<b>A file or a folder cannot be read or written.</b> It may be open in another program, or the disk is full.");
    case "configNoCopy":
      return tr("<b>There is no copy of the settings in this folder.</b>");
    case "configBrokenCopy":
      return tr("<b>The copy of the settings is damaged</b> and cannot be used.");
    case "configPortableUnavailable":
      return tr("<b>Portable mode cannot be changed from this copy of SaveState.</b>");
    case "configAlreadyThere":
      return tr("<b>The settings are already in this folder.</b>");
    case "outsideSandbox":
    case "notWithSandbox":
    case "noConfigDir":
    case "noSandbox":
      return tr("<b>This is a test version of SaveState:</b> it works only inside its test folder.");

    // The system
    case "autoBackupRunning":
      return tr("<b>Another SaveState is already making the automatic backups.</b>");
    case "processList":
    case "processListUnsupported":
      return tr("<b>SaveState cannot see which programs are open,</b> so it cannot tell when a game is closed.");
    case "appExeNotFound":
      return tr("<b>The program file of SaveState was not found.</b> Install SaveState again.");
    case "noDesktopFolder":
      return tr("<b>The desktop folder was not found.</b>");
    case "shortcut":
      return tr("<b>The shortcut could not be created on the desktop.</b>");
    case "autostartUnsupported":
      return tr("<b>This system cannot start SaveState by itself.</b>");
    case "autostart":
      return tr("<b>The automatic start of SaveState could not be changed.</b>");
    case "openFolder":
      return tr("<b>The folder could not be opened.</b>");
    case "openPage":
    case "badAddress":
      return tr("<b>The web page could not be opened.</b>");
    case "restart":
      return tr("<b>SaveState could not start again by itself.</b> Close it and open it again.");
    default:
      return unknownProblem();
  }
}

/** The same words without bold, on one line. */
export function errorLine(problem: ProblemFacts): string {
  return plainText(errorHtml(problem));
}

/** Only the bold words: they tell the problem and fit the status line. */
export function errorShort(problem: ProblemFacts): string {
  const bold = [...errorHtml(problem).matchAll(/<b>(.*?)<\/b>/g)].map((match) => plainText(match[1] ?? ""));
  return bold.map((words) => words.replace(/[.,:。、，：]$/, "")).join(" - ");
}

/** At most this many paths are listed under an error. */
const LISTED = 8;

/** Codes whose `details` are names already in the words, or are no paths. */
const DETAILS_IN_THE_WORDS = new Set(["profileExists", "invalidProfileName", "steamGameNotInstalled"]);

/** The words and, under them, the paths they are about. */
export function errorBox(problem: ProblemFacts): string {
  const details = DETAILS_IN_THE_WORDS.has(problem.code ?? "") ? [] : (problem.details ?? []);
  const lines = details.slice(0, LISTED).map((path) => `• ${escapeHtml(path)}`);
  if (details.length > LISTED) lines.push(tr("... and {0} more", details.length - LISTED));
  return [errorHtml(problem), ...(lines.length ? ["", ...lines] : [])].join("<br>");
}

/** Why some profiles were not backed up or restored, one under the other. */
export function outcomesBox(outcomes: ProfileOutcome[]): string {
  const blocks = outcomes.slice(0, LISTED).map((outcome) => `<b>${escapeHtml(outcome.profile)}</b><br>${errorBox(outcome)}`);
  if (outcomes.length > LISTED) blocks.push(tr("... and {0} more", outcomes.length - LISTED));
  return blocks.join("<br><br>");
}

/** The saves a finished backup does not hold; null = it holds them all. */
export function leftOutBox(outcomes: ProfileOutcome[]): string | null {
  const files = outcomes.flatMap((outcome) => outcome.notes.filter((note) => note.code === "fileLeftOut").map((note) => note.path ?? ""));
  if (files.length === 0) return null;
  const lines = files.slice(0, LISTED).map((path) => `• ${escapeHtml(path)}`);
  if (files.length > LISTED) lines.push(tr("... and {0} more", files.length - LISTED));
  const words = tr("<b>These files are not in the backup, because they cannot be read.</b> Close the game, then make another backup.");
  return [words, "", ...lines].join("<br>");
}

/** What a finished backup or restore left undone, for the status line. */
export function noteText(note: OutcomeNote): string {
  switch (note.code) {
    case "fileLeftOut":
      return tr("Not in the backup, it cannot be read: {0}", note.path ?? "");
    case "oldBackupNotDeleted":
      return tr("This old backup could not be deleted: {0}", note.path ?? "");
    case "oldBackupsKept":
      return tr("The old backups were not deleted.");
    case "oldSavesNotDeleted":
      return tr("The replaced saves could not be deleted, you can delete them: {0}", note.path ?? "");
  }
}

/** "3 backups could not be deleted" (Manage Backups). */
export function notDeletedText(count: number): string {
  return trn(
    "<b>{0} backup could not be deleted.</b> It may be open in another program.",
    "<b>{0} backups could not be deleted.</b> They may be open in another program.",
    count,
  );
}
