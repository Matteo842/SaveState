// updates.ts — the words of the update dialog and the state of its mark in
// the title bar, from what src/updates.rs sends.

import type { UpdateState } from "../api/types";
import { errorLine } from "./errors";
import { formatSize } from "./format";
import { tr } from "./i18n";

export type IndicatorMark = "available" | "downloading" | "downloaded" | "error";

/** What the title bar shows; null = nothing. A skipped release shows
 *  nothing, but a download the user started does. */
export function indicatorMark(update: UpdateState): IndicatorMark | null {
  switch (update.state) {
    case "available":
      return update.release?.newer && !update.release.skipped ? "available" : null;
    case "downloading":
    case "downloaded":
      return update.state;
    case "failed":
      return "error";
    default:
      return null;
  }
}

export function indicatorTooltip(mark: IndicatorMark): string {
  switch (mark) {
    case "available":
      return tr("Update available - click for details");
    case "downloading":
      return tr("Downloading update - click to view progress");
    case "downloaded":
      return tr("Update ready - click to install");
    default:
      return tr("Update error - click for details");
  }
}

/** 0-100, or null while the size is not known. */
export function percent(done: number, total: number): number | null {
  return total > 0 ? Math.max(0, Math.min(100, Math.floor((done * 100) / total))) : null;
}

/** "42%  (8.4 MB / 20.0 MB)" */
export function progressText(done: number, total: number): string {
  const value = percent(done, total);
  return value === null ? formatSize(done) : `${value}%  (${formatSize(done)} / ${formatSize(total)})`;
}

/** What went wrong, in plain words. The English detail is in the log. */
export function updateProblem(code: string): string {
  switch (code) {
    case "updateNetwork":
    case "updateBadAnswer":
      return tr("GitHub could not be reached. Check your internet connection and try again.");
    case "updateRateLimited":
      return tr("GitHub answered too many requests from this connection. Try again later.");
    case "updateNoRelease":
    case "updateNoAsset":
    case "updateUnsigned":
    case "updateUnknownVersion":
      return tr("The new version is not ready for this computer yet. Try again later.");
    case "updateNoKey":
      return tr("This copy of SaveState cannot verify updates, so it never installs them by itself.");
    case "updateIo":
      return tr("The files of the update could not be written. The disk may be full, or SaveState may not write in its folder.");
    case "updateRollbackFailed":
      return tr("The new version did not start and the previous one could not be put back. Download SaveState again from its page.");
    case "updateCancelled":
    case "cancelled":
      return tr("The update was stopped.");
    case "updateManaged":
      return tr("SaveState was installed with a package manager. To update it, run this command:");
    case "updateStore":
      return tr("SaveState was installed from the Microsoft Store, which updates it by itself. A new version can arrive there a few days later.");
    case "updateFlatpak":
      return tr("SaveState was installed from a .flatpak file. To update it, download the new .flatpak from the GitHub page and open it.");
    case "updateNotInstallable":
      return tr("SaveState cannot replace itself in this folder.");
    case "updateBadSignature":
    case "updateAuthenticode":
    case "updateIncomplete":
    case "updateBadZip":
    case "updateRefusedAddress":
      return tr("The downloaded file is damaged or not genuine, so it was not installed.");
    case "updateDidNotStart":
      return tr("The new version did not start, so the previous one was put back. Nothing was lost.");
    case "busy":
      return tr("A backup, a restore or a cloud transfer is running. Wait for it to finish, then try again.");
    case "notWithSandbox":
      return tr("This is a test configuration: SaveState does not look for updates.");
    default:
      return errorLine({ code });
  }
}
