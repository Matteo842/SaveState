// AutoBackupBox.tsx — "Automatic Backup" of the profile editor (3.x
// SaveState_gui.py `auto_backup_group`): on/off, when to back up, the
// game's program or the interval, and the upload to the cloud. Same fields
// and questions as 3.4; ProfileEditor.tsx saves the values.

import { useCallback, useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { AutoBackupEdit, AutoBackupMode, OnlineSyncView } from "../api/types";
import { asErrorView } from "../api/types";
import { tr } from "../common/i18n";
import { onlineSyncReason } from "../common/notices";
import { type MessageOptions, yesNo } from "../dialogs/Dialog";
import autoBackupIllustration from "@icons/auto_backup_illustration.png";
import { SpinBox } from "./SpinBox";

/** 3.x MIN_AUTO_BACKUP_INTERVAL_WITH_SYNC_MINUTES; the service has it too. */
export const MIN_INTERVAL_WITH_SYNC = 15;

const DAY = 1440;
const HOUR = 60;

/** The largest whole unit (3.x `_load_auto_backup_into_editor`). */
export function intervalParts(minutes: number): { value: number; unit: number } {
  for (const unit of [DAY, HOUR]) if (minutes % unit === 0) return { value: minutes / unit, unit };
  return { value: minutes, unit: 1 };
}

/** "A.exe, B.exe" → its names. */
export function processNames(text: string): string[] {
  return text
    .split(",")
    .map((name) => name.trim())
    .filter(Boolean);
}

interface ProcessFieldProps {
  text: string;
  onChange: (text: string) => void;
  /** The program found from the profile: first and green, also when it is
   *  not running. */
  detected: string | null;
  running: string[];
  tooltip: string;
}

/** A text field with a list under it (an editable QComboBox). */
function ProcessField({ text, onChange, detected, running, tooltip }: ProcessFieldProps) {
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [place, setPlace] = useState<{ left: number; width: number; top?: number; bottom?: number; height: number } | null>(null);
  const [active, setActive] = useState(0);
  const names = [
    ...(detected ? [detected] : []),
    ...running.filter((name) => name.toLowerCase() !== detected?.toLowerCase()),
  ];

  const open = () => {
    const field = box.current?.getBoundingClientRect();
    if (!field || names.length === 0) return;
    // Where there is more room: the field is near the bottom of the window.
    const below = window.innerHeight - field.bottom - 8;
    const above = field.top - 8;
    const height = Math.min(220, Math.max(below, above));
    const at = below >= Math.min(220, above) ? { top: field.bottom } : { bottom: window.innerHeight - field.top };
    setActive(Math.max(0, names.findIndex((name) => name === text)));
    input.current?.focus();
    setPlace({ left: field.left, width: field.width, height, ...at });
  };
  const pick = (name: string) => {
    onChange(name);
    setPlace(null);
  };

  useEffect(() => {
    if (!place) return;
    const outside = (event: MouseEvent) => {
      const target = event.target as Node;
      if (!box.current?.contains(target) && !list.current?.contains(target)) setPlace(null);
    };
    const gone = () => setPlace(null);
    window.addEventListener("mousedown", outside);
    window.addEventListener("resize", gone);
    return () => {
      window.removeEventListener("mousedown", outside);
      window.removeEventListener("resize", gone);
    };
  }, [place]);
  useEffect(() => {
    if (place) list.current?.children[active]?.scrollIntoView({ block: "nearest" });
  }, [place, active]);

  return (
    <div
      ref={box}
      className="process-field"
      title={tooltip}
      onKeyDown={(event) => {
        if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          if (!place) open();
          else setActive(Math.min(names.length - 1, Math.max(0, active + (event.key === "ArrowDown" ? 1 : -1))));
        } else if (place && event.key === "Enter") {
          event.preventDefault();
          if (names[active]) pick(names[active]);
        } else if (place && event.key === "Escape") {
          event.stopPropagation();
          setPlace(null);
        }
      }}
    >
      <input
        ref={input}
        className="text-input"
        value={text}
        spellCheck={false}
        onChange={(event) => onChange(event.target.value)}
        aria-label={tr("Game process:")}
      />
      <button type="button" className="process-arrow" tabIndex={-1} onClick={() => (place ? setPlace(null) : open())} />
      {place && (
        <ul
          ref={list}
          className="process-list"
          data-pad-popup
          style={{ left: place.left, width: place.width, top: place.top, bottom: place.bottom, maxHeight: place.height }}
        >
          {names.map((name, index) => (
            <li
              key={name}
              className={`${index === active ? "active" : ""} ${name === detected ? "detected" : ""}`}
              onMouseEnter={() => setActive(index)}
              onClick={() => pick(name)}
            >
              {name}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** The automatic backup as the editor holds it. */
export interface AutoBackupDraft {
  enabled: boolean;
  mode: AutoBackupMode;
  intervalValue: number;
  /** Minutes in one unit of the interval. */
  intervalUnit: number;
  processText: string;
  syncOnline: boolean;
}

export function toEdit(draft: AutoBackupDraft): AutoBackupEdit {
  return {
    enabled: draft.enabled,
    mode: draft.mode,
    intervalMinutes: draft.intervalValue * draft.intervalUnit,
    processNames: processNames(draft.processText),
    syncOnline: draft.syncOnline,
  };
}

interface Props {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  draft: AutoBackupDraft;
  onChange: (patch: Partial<AutoBackupDraft>) => void;
  detected: string | null;
}

export function AutoBackupBox({ service, ask, addLog, draft, onChange, detected }: Props) {
  const [running, setRunning] = useState<string[]>([]);
  const [unsupported, setUnsupported] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [online, setOnline] = useState<OnlineSyncView | null>(null);
  const log = useRef(addLog);
  useEffect(() => {
    log.current = addLog;
  });

  const scan = useCallback(async () => {
    setScanning(true);
    try {
      setRunning(await service.runningPrograms());
    } catch (error) {
      const problem = asErrorView(error);
      setUnsupported(problem.code === "processListUnsupported");
      log.current(`programs: ${problem.message}`);
    } finally {
      setScanning(false);
    }
  }, [service]);

  useEffect(() => {
    void Promise.resolve().then(scan);
    service
      .onlineSync()
      .then(setOnline)
      .catch((error) => log.current(`cloud: ${asErrorView(error).message}`));
  }, [service, scan]);

  /** Automatic backup needs SaveState to stay open in the tray. */
  const switchOn = async (enabled: boolean) => {
    onChange({ enabled });
    if (!enabled) return;
    try {
      const settings = await service.settingsForEdit();
      if (settings.minimizeToTray || settings.periodicSync) return;
      const answer = await ask({
        title: tr("Minimize to tray required"),
        text: tr(
          'Automatic backup needs SaveState to keep running in the background after you close the window.<br><br><b>The "Minimize to tray on close" setting is currently off. Enable it now</b> so automatic backup can work?',
        ),
        rich: true,
        icon: "question",
        buttons: yesNo(true),
      });
      if (answer === "yes") await service.setMinimizeToTray(true);
      else onChange({ enabled: false });
    } catch (error) {
      onChange({ enabled: false });
      addLog(`settings: ${asErrorView(error).message}`);
      await ask({ title: tr("Save Error"), text: tr("Failed to save settings to file."), icon: "warning" });
    }
  };

  const switchSync = async (syncOnline: boolean) => {
    onChange({ syncOnline });
    if (!syncOnline) return;
    const view = await service.onlineSync().catch(() => null);
    if (view) setOnline(view);
    if (!view?.available) {
      onChange({ syncOnline: false });
      await ask({
        title: tr("Online sync unavailable"),
        text: tr(
          "Cannot enable online sync:\n\n{0}\n\nOpen the Cloud panel, configure your cloud provider, and connect before turning on this option.",
          view ? onlineSyncReason(view) : tr("the cloud provider is unavailable"),
        ),
        icon: "warning",
      });
      return;
    }
    const minutes = draft.intervalValue * draft.intervalUnit;
    if (draft.mode === "process_close" || minutes >= MIN_INTERVAL_WITH_SYNC) return;
    const answer = await ask({
      title: tr("Backup interval too short"),
      text: tr(
        "Online sync uploads each automatic backup to the cloud.<br><br><b>With online sync enabled, the backup interval cannot be shorter than {0} minutes.</b><br><br>Your current interval is {1} minute(s). Increase it to {0} minutes?",
        MIN_INTERVAL_WITH_SYNC,
        minutes,
      ),
      rich: true,
      icon: "question",
      buttons: yesNo(true),
    });
    if (answer === "yes") onChange({ intervalValue: MIN_INTERVAL_WITH_SYNC, intervalUnit: 1 });
    else onChange({ syncOnline: false });
  };

  let syncTooltip = tr(
    "After each automatic backup, upload the newest backup to your configured cloud provider. Upload only; requires an active connection. Minimum backup interval: {0} minutes.",
    MIN_INTERVAL_WITH_SYNC,
  );
  if (online && !online.available) {
    syncTooltip = draft.syncOnline
      ? tr(
          "Online sync is ON for this profile but paused: {0}. Local automatic backups still run. Connect in the Cloud panel to resume uploading.",
          onlineSyncReason(online),
        )
      : tr(
          "Online sync unavailable: {0}. Connect and configure a cloud provider in the Cloud panel to enable it.",
          onlineSyncReason(online),
        );
  }
  const processTooltip = unsupported
    ? tr("Process detection is not supported on this platform.")
    : tr(
        "Name of the game's program (e.g. Game.exe). The one found from this profile is shown in green; then come the running programs, those using most memory first. You can also type a name.",
      );

  return (
    <>
      <label className="check-row check-row-slot">
        <input type="checkbox" checked={draft.enabled} onChange={(event) => void switchOn(event.target.checked)} />
        {tr("Enable automatic backup")}
      </label>
      <fieldset className={`group sub-group ${draft.enabled ? "" : "dimmed"}`} disabled={!draft.enabled}>
        <legend>{tr("Automatic Backup")}</legend>
        <div className="sub-body">
          <div className="form-grid auto-grid">
            <span className="field-label">{tr("Trigger:")}</span>
            <div className="half-field">
              <select className="combo" value={draft.mode} onChange={(event) => onChange({ mode: event.target.value as AutoBackupMode })}>
                <option value="process_close">{tr("When the game is closed")}</option>
                <option value="interval_changed">{tr("When save files change")}</option>
                <option value="interval_fixed">{tr("On a fixed schedule")}</option>
              </select>
            </div>
            {draft.mode === "process_close" ? (
              <>
                <span className="field-label">{tr("Game process:")}</span>
                <div className="process-row">
                  <ProcessField
                    text={draft.processText}
                    onChange={(processText) => onChange({ processText })}
                    detected={detected}
                    running={running}
                    tooltip={processTooltip}
                  />
                  <button
                    type="button"
                    className="panel-button"
                    disabled={scanning || unsupported}
                    title={tr("Reload the running programs (most memory first, system programs hidden)")}
                    onClick={() => void scan()}
                  >
                    {tr("Refresh")}
                  </button>
                </div>
              </>
            ) : (
              <>
                <span className="field-label">{draft.mode === "interval_changed" ? tr("Check every:") : tr("Back up every:")}</span>
                <div className="interval-row">
                  <SpinBox
                    className="interval-input"
                    value={draft.intervalValue}
                    min={1}
                    max={9999}
                    onChange={(intervalValue) => onChange({ intervalValue })}
                  />
                  <select
                    className="combo unit-combo"
                    value={draft.intervalUnit}
                    onChange={(event) => onChange({ intervalUnit: Number(event.target.value) })}
                  >
                    <option value={1}>{tr("Minutes")}</option>
                    <option value={HOUR}>{tr("Hours")}</option>
                    <option value={DAY}>{tr("Days")}</option>
                  </select>
                </div>
              </>
            )}
            <label className="check-row form-span" title={syncTooltip}>
              <input type="checkbox" checked={draft.syncOnline} onChange={(event) => void switchSync(event.target.checked)} />
              {tr("Sync backups online (upload to cloud)")}
            </label>
          </div>
          <img
            className="illustration"
            src={autoBackupIllustration}
            width={104}
            height={104}
            alt=""
            title={tr("Automatic backup keeps your saves safe on a schedule, when files change, or when the game closes.")}
          />
        </div>
      </fieldset>
    </>
  );
}
