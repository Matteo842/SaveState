// ManageBackupsDialog.tsx — "Manage Backups for <profile>"
// (dialogs/manage_backups_dialog.py): the backups with their lock box,
// Delete All, Delete Selected, Close. A locked backup is never deleted.

import { useCallback, useEffect, useState } from "react";
import type { Service } from "../api/service";
import type { BackupRow, ErrorView, ProfileRow } from "../api/types";
import { backupLabel, baseName } from "../common/format";
import { tr } from "../common/i18n";
import { Icon } from "../gui_components/svg_icons";
import { Dialog, type MessageOptions, yesNo } from "./Dialog";

interface Props {
  service: Service;
  profile: ProfileRow;
  ask: (options: MessageOptions) => Promise<string | null>;
  onClose: () => void;
}

export function ManageBackupsDialog({ service, profile, ask, onClose }: Props) {
  const [backups, setBackups] = useState<BackupRow[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [working, setWorking] = useState(false);

  const reload = useCallback(async () => {
    try {
      setBackups(profile.isGroup ? [] : await service.listBackups(profile.id));
    } catch {
      setBackups([]);
    }
  }, [service, profile]);

  // First load, started after the first render.
  useEffect(() => {
    void Promise.resolve().then(reload);
  }, [reload]);

  const fail = (title: string, error: unknown) =>
    ask({ title, text: (error as ErrorView).message ?? String(error), icon: "warning" });

  const toggleLock = async (backup: BackupRow) => {
    try {
      await service.setLock(profile.id, backup.locked ? null : backup.path);
    } catch (error) {
      await fail(backup.locked ? tr("Unlock Failed") : tr("Lock Failed"), error);
    }
    await reload();
  };

  const deleteSelected = async () => {
    const backup = backups?.find((row) => row.path === selected);
    if (!backup) return;
    const name = baseName(backup.path);
    if (backup.locked) {
      await ask({
        title: tr("Backup Locked"),
        text: tr("Cannot delete '{0}'.\n\nThis backup is locked. Unlock it first to delete.", name),
        icon: "warning",
      });
      return;
    }
    const answer = await ask({
      title: tr("Confirm Deletion"),
      text: tr(
        "Are you sure you want to PERMANENTLY delete the backup file:\n\n{0}\n\nThis action cannot be undone!",
        name,
      ),
      icon: "warning",
      buttons: yesNo(false),
    });
    if (answer !== "yes") return;
    setWorking(true);
    try {
      const report = await service.deleteBackups(profile.id, [backup.path]);
      if (report.deleted.length === 1) {
        await ask({ title: tr("Success"), text: tr("File '{0}' deleted successfully.", name), icon: "information" });
      } else {
        const reason = report.failed[0]?.[1] ?? "";
        await ask({ title: tr("Deletion Error"), text: tr("ERROR OS during deletion of '{0}': {1}", name, reason), icon: "critical" });
      }
    } catch (error) {
      await fail(tr("Deletion Error"), error);
    } finally {
      setWorking(false);
      setSelected(null);
      await reload();
    }
  };

  const deleteAll = async () => {
    if (!backups || backups.length === 0) return;
    const locked = backups.filter((row) => row.locked).length;
    const text =
      locked > 0
        ? tr(
            "Are you sure you want to PERMANENTLY delete {0} backup(s) for profile '{1}'?\n\nNote: {2} locked backup(s) will be skipped.\n\nThis action cannot be undone!",
            backups.length - locked,
            profile.name,
            locked,
          )
        : tr(
            "Are you sure you want to PERMANENTLY delete ALL {0} backup(s) for profile '{1}'?\n\nThis action cannot be undone!",
            backups.length,
            profile.name,
          );
    const answer = await ask({ title: tr("Confirm Delete All"), text, icon: "warning", buttons: yesNo(false) });
    if (answer !== "yes") return;
    setWorking(true);
    try {
      const report = await service.deleteBackups(
        profile.id,
        backups.filter((row) => !row.locked).map((row) => row.path),
      );
      const skipped = report.keptLocked.length + locked;
      if (report.failed.length === 0) {
        let message = tr("Successfully deleted {0} backup(s).", report.deleted.length);
        if (skipped > 0) message += tr("\n{0} locked backup(s) were skipped.", skipped);
        await ask({ title: tr("Success"), text: message, icon: "information" });
      } else {
        let message = tr("Deleted {0} backup(s).\nFailed to delete {1} backup(s).", report.deleted.length, report.failed.length);
        if (skipped > 0) message += `\n${tr("{0} locked backup(s) were skipped.", skipped)}`;
        await ask({ title: tr("Partial Success"), text: message, icon: "warning" });
      }
    } catch (error) {
      await fail(tr("Deletion Error"), error);
    } finally {
      setWorking(false);
      setSelected(null);
      await reload();
    }
  };

  const empty = backups !== null && backups.length === 0;
  return (
    <Dialog title={tr("Manage Backups for {0}", profile.name)} onClose={onClose} width={550} height={260}>
      <div className={`backup-table ${empty ? "disabled" : ""}`} role="listbox" aria-label={tr("Backup")}>
        <div className="backup-header">
          <div className="cell col-backup">{tr("Backup")}</div>
          <div className="cell col-lock">{tr("Lock")}</div>
        </div>
        {empty && (
          <div className="backup-row">
            <div className="cell col-backup">{tr("No backups found.")}</div>
            <div className="cell col-lock" />
          </div>
        )}
        {backups?.map((backup) => (
          <div
            key={backup.path}
            role="option"
            aria-selected={selected === backup.path}
            className={`backup-row ${selected === backup.path ? "selected" : ""}`}
            onMouseDown={() => setSelected(backup.path)}
          >
            <div className="cell col-backup">
              <span className="item-text">{backupLabel(backup.fileName, backup.time)}</span>
              {backup.note && (
                <span className="item-note" title={backup.note}>
                  <Icon name="note" size={18} />
                </span>
              )}
            </div>
            <div className="cell col-lock">
              <button
                type="button"
                className={`lock-box ${backup.locked ? "locked" : ""}`}
                title={backup.locked ? tr("Click to unlock this backup") : tr("Click to lock this backup (protects from deletion)")}
                disabled={working}
                onMouseDown={(event) => event.stopPropagation()}
                onClick={() => toggleLock(backup)}
              >
                {backup.locked && <Icon name="lock" size={18} />}
              </button>
            </div>
          </div>
        ))}
      </div>
      <div className="dialog-buttons">
        <button type="button" className="danger-button" disabled={working || empty} onClick={deleteAll}>
          <Icon name="trash" size={16} />
          {tr("Delete All")}
        </button>
        <button type="button" className="danger-button" data-pad-key="View/Select" disabled={working || !selected} onClick={deleteSelected}>
          <Icon name="trash" size={16} />
          {tr("Delete Selected")}
        </button>
        <button type="button" onClick={onClose}>
          {tr("Close")}
        </button>
      </div>
    </Dialog>
  );
}
