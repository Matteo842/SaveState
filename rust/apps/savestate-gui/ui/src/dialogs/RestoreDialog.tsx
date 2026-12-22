// RestoreDialog.tsx — "Restore Backup for <profile>" (dialogs/restore_dialog.py):
// the newest backup in bold, the others under OLDER BACKUPS, lock and note
// icons, Load from ZIP..., Restore Selected. Resolves with the zip to restore.
// An xemu profile also gets one line about its disk image: xemu must be
// closed, and a disk that cannot be used blocks the restore here.

import { useEffect, useState } from "react";
import type { Service } from "../api/service";
import type { BackupRow, ProfileRow, RestoreDiskView } from "../api/types";
import { errorLine } from "../common/errors";
import { backupLabel, baseName, escapeHtml } from "../common/format";
import { tr } from "../common/i18n";
import { Icon } from "../gui_components/svg_icons";
import { Dialog } from "./Dialog";

/** How often a disk that cannot be used is looked at again (xemu closed?). */
const DISK_AGAIN_MS = 2000;

/** The line about the xemu disk (rich text). */
function diskText(disk: RestoreDiskView): string {
  const path = escapeHtml(disk.path);
  switch (disk.state) {
    case "missing":
      return tr("<b>The xemu disk was not found</b>: {0}", path);
    case "xemuRunning":
      return tr("<b>xemu is open</b>: close it to restore. Disk: {0}", path);
    case "unusable":
      return tr("<b>The xemu disk cannot be used</b> (read-only, damaged or open in another program): {0}", path);
    default:
      return tr("<b>Keep xemu closed</b> while restoring. Disk: {0}", path);
  }
}

interface Props {
  service: Service;
  profile: ProfileRow;
  onDone: (archive: string | null) => void;
}

export function RestoreDialog({ service, profile, onDone }: Props) {
  const [backups, setBackups] = useState<BackupRow[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [zip, setZip] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    service
      .listBackups(profile.id)
      .then((rows) => live && setBackups(rows))
      .catch(() => live && setBackups([]));
    return () => {
      live = false;
    };
  }, [service, profile.id]);

  // undefined = not known yet, null = not an xemu profile.
  const [disk, setDisk] = useState<RestoreDiskView | null | undefined>(undefined);
  useEffect(() => {
    let live = true;
    let timer: number | undefined;
    const look = () =>
      service
        .restoreDisk(profile.id)
        .catch(() => null) // The restore makes the same checks.
        .then((view) => {
          if (!live) return;
          setDisk(view);
          if (view && view.state !== "ready") timer = window.setTimeout(look, DISK_AGAIN_MS);
        });
    void look();
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [service, profile.id]);
  const blocked = disk === undefined || (disk !== null && disk.state !== "ready");
  const restore = (archive: string | null) => {
    if (archive && !blocked) onDone(archive);
  };

  const loadZip = async () => {
    const picked = await service.pickZip(profile.id, tr("Select Backup ZIP File"));
    if (picked) {
      setZip(picked);
      setSelected(picked);
    }
  };

  const clearZip = () => {
    setZip(null);
    setSelected(null);
  };

  const empty = backups !== null && backups.length === 0 && !zip;
  const item = (backup: BackupRow, index: number) => {
    const tips = [];
    if (index === 0) tips.push(tr("Most recent backup"));
    if (backup.locked) tips.push(tr("This backup is locked (protected from deletion)"));
    return (
      <div
        key={backup.path}
        role="option"
        aria-selected={selected === backup.path}
        className={`list-item ${index === 0 ? "newest" : ""} ${selected === backup.path ? "selected" : ""}`}
        title={tips.join("\n") || undefined}
        onMouseDown={() => setSelected(backup.path)}
        onDoubleClick={() => restore(backup.path)}
      >
        {backup.locked && <Icon name="lock" size={16} className="item-icon" />}
        <span className="item-text">{backupLabel(backup.fileName, backup.time)}</span>
        {backup.note && (
          <span className="item-note" title={backup.note}>
            <Icon name="note" size={18} />
          </span>
        )}
      </div>
    );
  };

  return (
    <Dialog title={tr("Restore Backup for {0}", profile.name)} onClose={() => onDone(null)} width={450}>
      <div className="dialog-label">{zip ? tr("Ready to restore from ZIP:") : tr("Select the backup to restore from:")}</div>
      {empty && <div className="dialog-label">{tr("No backups found for this profile.")}</div>}
      <div className={`list-box ${empty ? "disabled" : ""}`} role="listbox">
        {zip ? (
          <div
            role="option"
            aria-selected={selected === zip}
            className={`list-item ${selected === zip ? "selected" : ""}`}
            title={zip}
            onMouseDown={() => setSelected(zip)}
            onDoubleClick={() => restore(zip)}
          >
            <span className="item-text">{baseName(zip)}</span>
          </div>
        ) : (
          backups?.flatMap((backup, index) =>
            index === 1
              ? [
                  <div key="separator" className="list-separator" aria-hidden="true">
                    <span>{tr("OLDER BACKUPS")}</span>
                  </div>,
                  item(backup, index),
                ]
              : [item(backup, index)],
          )
        )}
      </div>
      <div className="dialog-row">
        <button type="button" onClick={loadZip}>
          <Icon name="openFolder" size={16} />
          <span>{tr("  Load from ZIP...").trim()}</span>
        </button>
        {zip && (
          <button type="button" onClick={clearZip}>
            {tr("Clear Selection")}
          </button>
        )}
      </div>
      {disk && (
        <div
          className={`restore-disk ${disk.state === "ready" ? "" : "problem"}`}
          role={disk.state === "ready" ? undefined : "alert"}
          title={disk.code ? errorLine({ code: disk.code }) : undefined}
          dangerouslySetInnerHTML={{ __html: diskText(disk) }}
        />
      )}
      <div className="dialog-buttons">
        <button type="button" className="save-button" disabled={!selected || blocked} onClick={() => restore(selected)}>
          {tr("Restore Selected")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
