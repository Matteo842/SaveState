// ManageBackupsDialog.tsx — "Manage Backups for <profile>"
// (dialogs/manage_backups_dialog.py): the backups with their size and lock
// box, Delete All, Delete Selected, Close. A locked backup is never deleted.
// What was deleted is gone from the list: no message says it again.

import { useCallback, useEffect, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type BackupRow, type ProfileRow } from "../api/types";
import { errorBox, notDeletedText } from "../common/errors";
import { backupLabel, baseName, escapeHtml, formatSize } from "../common/format";
import { tr } from "../common/i18n";
import { logLine } from "../common/log";
import { Icon, TrashIcon } from "../gui_components/svg_icons";
import { Dialog, deleteOrCancel, type MessageOptions } from "./Dialog";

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
    } catch (error) {
      logLine("error", `list of the backups: ${asErrorView(error).message}`);
      setBackups([]);
    }
  }, [service, profile]);

  // First load, started after the first render.
  useEffect(() => {
    void Promise.resolve().then(reload);
  }, [reload]);

  const fail = (title: string, error: unknown) => {
    const problem = asErrorView(error);
    logLine("error", `${title}: ${problem.message}`);
    return ask({ title, text: errorBox(problem), rich: true, icon: "warning" });
  };
  /** `failed`: the path and the reason, which the service already logged. */
  const tellNotDeleted = (failed: [string, string][]) =>
    ask({
      title: tr("Deletion Error"),
      text: [notDeletedText(failed.length), "", ...failed.map(([path]) => `• ${escapeHtml(baseName(path))}`)].join("<br>"),
      rich: true,
      icon: "warning",
    });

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
    if (backup.locked) {
      await ask({
        title: tr("Backup Locked"),
        text: errorBox({ code: "lockedBackup" }),
        rich: true,
        icon: "warning",
      });
      return;
    }
    const answer = await ask({
      title: tr("Confirm Deletion"),
      text: tr(
        "<b>Delete this backup forever?</b> It cannot be recovered.<br><br>{0}",
        escapeHtml(backupLabel(backup.fileName, backup.time)),
      ),
      rich: true,
      icon: "warning",
      buttons: deleteOrCancel(),
    });
    if (answer !== "yes") return;
    setWorking(true);
    try {
      const report = await service.deleteBackups(profile.id, [backup.path]);
      if (report.failed.length > 0) await tellNotDeleted(report.failed);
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
            "<b>Delete forever the backups of '{0}' that are not locked?</b> They cannot be recovered.<br><br>To delete: {1}. Locked, they stay: {2}.",
            escapeHtml(profile.name),
            backups.length - locked,
            locked,
          )
        : tr(
            "<b>Delete forever all the backups of '{0}'?</b> They cannot be recovered.<br><br>To delete: {1}.",
            escapeHtml(profile.name),
            backups.length,
          );
    const answer = await ask({ title: tr("Confirm Delete All"), text, rich: true, icon: "warning", buttons: deleteOrCancel() });
    if (answer !== "yes") return;
    setWorking(true);
    try {
      const report = await service.deleteBackups(
        profile.id,
        backups.filter((row) => !row.locked).map((row) => row.path),
      );
      if (report.failed.length > 0) await tellNotDeleted(report.failed);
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
    <Dialog title={tr("Manage Backups for {0}", profile.name)} onClose={onClose} width={580}>
      <div className={`backup-table ${empty ? "disabled" : ""}`} role="listbox" aria-label={tr("Backup")}>
        <div className="backup-header">
          <div className="cell col-backup">{tr("Backup")}</div>
          <div className="cell col-size">{tr("Size")}</div>
          <div className="cell col-lock">{tr("Lock")}</div>
        </div>
        {empty && (
          <div className="backup-row">
            <div className="cell col-backup">{tr("No backups found.")}</div>
            <div className="cell col-size" />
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
            <div className="cell col-size">{formatSize(backup.size)}</div>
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
          <TrashIcon size={16} />
          {tr("Delete All")}
        </button>
        <button type="button" className="danger-button" data-pad-key="View/Select" disabled={working || !selected} onClick={deleteSelected}>
          <TrashIcon size={16} />
          {tr("Delete Selected")}
        </button>
        <button type="button" onClick={onClose}>
          {tr("Close")}
        </button>
      </div>
    </Dialog>
  );
}
