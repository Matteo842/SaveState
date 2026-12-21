// SettingsDialog.tsx — "Application Settings", shown in place of the profile
// list (3.x SaveState_gui.py `settings_panel_group`, filled by
// `show_settings_panel`, saved by gui_handlers.py `handle_settings_save`).
// The first-launch dialog of 3.x (dialogs/settings_dialog.py) has the same
// settings and comes with the first-launch step.
//
// 4.0 saves what its engine uses: backup folder, limits, compression, space
// check, shortened paths, game icons, language, tray and start at login
// (the real entry of the system, not a value of settings.json). Portable
// mode, update check and global drag effect are shown as they are in
// settings.json but cannot be changed yet ("Not Implemented").

import { useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { AutostartState, SettingsView } from "../api/types";
import { asErrorView } from "../api/types";
import { escapeHtml } from "../common/format";
import { AUTO, currentLanguage, resolveLanguage, tr, trFor } from "../common/i18n";
import { LanguageButton, LanguageSelector } from "../gui_components/LanguageSelector";
import { sizeOptions } from "../gui_components/ProfileEditor";
import { SpinBox } from "../gui_components/SpinBox";
import { Icon } from "../gui_components/svg_icons";
import { type MessageOptions, yesNo } from "./Dialog";

interface Props {
  service: Service;
  notPorted: string;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  /** The saved values, or null for Exit. */
  onDone: (saved: SettingsView | null) => void;
}

const WINDOWS = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

/** A check box 4.0 cannot change yet: shown as saved, disabled. */
function FrozenCheck({ checked, label, tooltip }: { checked: boolean; label: string; tooltip: string }) {
  return (
    <span className="not-ported check-row-slot" title={tooltip}>
      <label className="check-row">
        <input type="checkbox" checked={checked} disabled readOnly />
        {label}
      </label>
    </span>
  );
}

export function SettingsPanel({ service, notPorted, ask, addLog, onDone }: Props) {
  const [view, setView] = useState<SettingsView | null>(null);
  const [selector, setSelector] = useState(false);
  const [saving, setSaving] = useState(false);
  const [autostart, setAutostart] = useState<AutostartState | null>(null);
  /** The check box, when the user changed it. */
  const [startChoice, setStartChoice] = useState<boolean | null>(null);
  /** The user agreed to turn automatic backup off everywhere. */
  const [disableAutoBackup, setDisableAutoBackup] = useState(false);
  const callbacks = useRef({ onDone, addLog });
  useEffect(() => {
    callbacks.current = { onDone, addLog };
  });

  useEffect(() => {
    let live = true;
    service
      .settingsForEdit()
      .then((loaded) => live && setView(loaded))
      .catch((error) => {
        callbacks.current.addLog(`settings: ${asErrorView(error).message}`);
        if (live) callbacks.current.onDone(null);
      });
    service
      .autostartState()
      .then((state) => live && setAutostart(state))
      .catch((error) => callbacks.current.addLog(`autostart: ${asErrorView(error).message}`));
    return () => {
      live = false;
    };
  }, [service]);

  if (!view) return <fieldset className="group panel-group" />;
  const change = (patch: Partial<SettingsView>) => setView({ ...view, ...patch });

  const browse = async () => {
    const picked = await service.pickFolder(tr("Select Base Folder for Backups"), view.backupBaseDir.trim() || null).catch(() => null);
    if (picked) change({ backupBaseDir: picked });
  };

  // Automatic backup and the periodic cloud sync work only while SaveState
  // stays open, so they keep "Minimize to tray" on.
  const autoProfiles = disableAutoBackup ? [] : view.autoBackupProfiles;
  const tray = view.minimizeToTray || view.periodicSync || autoProfiles.length > 0;
  const switchTray = async (minimizeToTray: boolean) => {
    if (minimizeToTray || autoProfiles.length === 0) {
      change({ minimizeToTray });
      if (minimizeToTray) setDisableAutoBackup(false);
      return;
    }
    const list = autoProfiles.map((name) => `• ${escapeHtml(name)}`).join("<br>");
    const answer = await ask({
      title: tr("Disable automatic backup?"),
      text:
        `${tr("Automatic backup needs SaveState to keep running in the system tray after you close the window.")}<br><br>` +
        tr(
          '<b>The following profile(s) have automatic backup enabled:</b><br><br>{0}<br><br>Turn off "Minimize to tray on close" and <b>disable automatic backup on all listed profiles?</b>',
          list,
        ),
      rich: true,
      icon: "warning",
      buttons: yesNo(false),
    });
    if (answer !== "yes") return;
    setDisableAutoBackup(true);
    change({ minimizeToTray: false });
  };
  let trayTooltip = "";
  if (view.periodicSync) {
    trayTooltip = tr("Forced ON because Periodic Sync is enabled in Cloud settings");
  } else if (autoProfiles.length > 0) {
    const names = autoProfiles.slice(0, 4).join(", ");
    trayTooltip = tr(
      "Required while automatic backup is enabled on: {0}. Uncheck to disable automatic backup on those profiles.",
      autoProfiles.length > 4 ? `${names}, +${autoProfiles.length - 4}` : names,
    );
  }

  const startReal = autostart?.view ?? null;
  const startOn = startChoice ?? startReal?.on ?? false;
  let startTooltip = "";
  if (autostart?.problem?.code === "notWithSandbox" || autostart?.problem?.code === "outsideSandbox") {
    startTooltip = tr("This is a test configuration: the real startup entry stays as it is.");
  } else if (autostart?.problem) {
    startTooltip = autostart.problem.message;
  } else if (startReal?.otherProgram) {
    startTooltip = tr("Now another copy of SaveState starts:\n{0}", startReal.entry);
  } else if (startReal?.turnedOffBySystem) {
    startTooltip = tr("Windows keeps this entry turned off: turn it on in Task Manager, \"Startup\" tab.");
  }

  /** The startup entry is of the system, not of settings.json: saved apart. */
  const saveAutostart = async () => {
    if (!startReal || startChoice === null || startChoice === startReal.on) return;
    try {
      const now = await service.setAutostart(startChoice);
      if (startChoice && now.turnedOffBySystem) {
        await ask({
          title: tr("Start on login"),
          text: tr("Windows keeps this entry turned off: turn it on in Task Manager, \"Startup\" tab."),
          icon: "warning",
        });
      }
    } catch (error) {
      addLog(`autostart: ${asErrorView(error).message}`);
      await ask({ title: tr("Start on login"), text: tr("Could not update the startup entry."), icon: "warning" });
    }
  };

  const save = async () => {
    setSaving(true);
    const edit = {
      backupBaseDir: view.backupBaseDir,
      createDir: false,
      maxBackups: view.maxBackups,
      maxSourceSizeMb: view.maxSourceSizeMb,
      compression: view.compression,
      checkFreeSpace: view.checkFreeSpace,
      shortenPaths: view.shortenPaths,
      showProfileIcons: view.showProfileIcons,
      minimizeToTray: tray,
      disableAutoBackup,
    };
    try {
      for (;;) {
        try {
          await service.updateSettings(edit);
          await saveAutostart();
          onDone(view);
          return;
        } catch (error) {
          const problem = asErrorView(error);
          const detail = problem.details[0] ?? view.backupBaseDir;
          if (problem.code === "pathNotFound" && !edit.createDir) {
            const answer = await ask({
              title: tr("Create Directory?"),
              text: tr("The path '{0}' does not exist.\nDo you want to create it?", detail),
              icon: "question",
              buttons: yesNo(true),
            });
            if (answer !== "yes") return;
            edit.createDir = true;
            continue;
          }
          switch (problem.code) {
            case "pathEmpty":
              await ask({ title: tr("Path Error"), text: tr("The path cannot be empty."), icon: "warning" });
              break;
            case "pathIsRoot":
              await ask({
                title: tr("Path Error"),
                text: tr(
                  "Cannot use a drive root ('{0}') as the save folder for '{1}'.\nPlease choose or create a specific subfolder.",
                  detail,
                  "Settings",
                ),
                icon: "warning",
              });
              break;
            case "pathNotFound":
              await ask({ title: tr("Path Error"), text: tr("The specified path does not exist:\n'{0}'", detail), icon: "warning" });
              break;
            case "io":
              await ask({
                title: tr("Creation Failed"),
                text: tr("Failed to create directory '{0}'.\n\nError: {1}", detail, problem.message),
                icon: "critical",
              });
              break;
            default:
              addLog(`settings: ${problem.message}`);
              await ask({ title: tr("Save Error"), text: tr("Failed to save settings to file."), icon: "warning" });
          }
          return;
        }
      }
    } finally {
      setSaving(false);
    }
  };

  // The language is saved at once, as 3.x LanguageButton._save_choice.
  const chooseLanguage = async (choice: string) => {
    setSelector(false);
    if (choice === view.language) return;
    try {
      await service.setLanguage(choice);
    } catch (error) {
      addLog(`language: ${asErrorView(error).message}`);
      await ask({ title: tr("Language"), text: tr("Unable to save the language setting."), icon: "warning" });
      return;
    }
    change({ language: choice });
    const next = resolveLanguage(choice, navigator.languages ?? [navigator.language]);
    if (next !== currentLanguage()) {
      // Written in the language just chosen, so who chose it can read it.
      await ask({
        title: await trFor(next, "Language"),
        text: await trFor(next, "The new language will be used the next time SaveState starts."),
        icon: "information",
      });
    }
  };

  const compressions = [
    { label: tr("Standard (Recommended)"), value: "standard" },
    { label: tr("Maximum (Slower)"), value: "maximum" },
    { label: tr("None (Faster)"), value: "stored" },
  ];
  if (!compressions.some((option) => option.value === view.compression)) {
    compressions.push({ label: view.compression, value: view.compression });
  }
  const tooltip = (text?: string) => (text ? `${text}\n${notPorted}` : notPorted);

  return (
    <fieldset className="group panel-group settings-group">
      <legend>{tr("Application Settings")}</legend>
      <div className="panel-body settings-body">
        <div className="settings-grid">
          <fieldset className="group sub-group settings-wide">
            <legend>{tr("Backup Base Path")}</legend>
            <div className="settings-box settings-row">
              <input
                className="text-input"
                value={view.backupBaseDir}
                onChange={(event) => change({ backupBaseDir: event.target.value })}
              />
              <button type="button" className="panel-button browse-wide" onClick={() => void browse()}>
                <Icon name="openFolder" size={16} />
                {tr("Browse...")}
              </button>
            </div>
          </fieldset>

          <fieldset className="group sub-group">
            <legend>{tr("Portable Mode")}</legend>
            <div className="settings-box">
              <FrozenCheck checked={view.portable} label={tr("Use only JSONs in backup folder (.savestate)")} tooltip={tooltip()} />
            </div>
          </fieldset>
          <fieldset className="group sub-group">
            <legend>{tr("Maximum Source Size for Backup")}</legend>
            <div className="settings-box">
              <select
                className="combo"
                value={view.maxSourceSizeMb}
                onChange={(event) => change({ maxSourceSizeMb: Number(event.target.value) })}
              >
                {sizeOptions(view.maxSourceSizeMb).map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>
          </fieldset>

          <fieldset className="group sub-group">
            <legend>{tr("Maximum Number of Backups per Profile")}</legend>
            <div className="settings-box settings-row">
              <SpinBox
                className="settings-spin"
                value={view.maxBackups}
                min={1}
                max={99}
                onChange={(maxBackups) => change({ maxBackups })}
              />
              <span className="field-label">{tr("backups per profile (.zip)")}</span>
            </div>
          </fieldset>
          <fieldset className="group sub-group">
            <legend>{tr("Backup Compression (.zip)")}</legend>
            <div className="settings-box">
              <select className="combo" value={view.compression} onChange={(event) => change({ compression: event.target.value })}>
                {compressions.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>
          </fieldset>

          <fieldset className="group sub-group">
            <legend>{tr("Space check/update")}</legend>
            <div className="settings-box">
              <label className="check-row">
                <input
                  type="checkbox"
                  checked={view.checkFreeSpace}
                  onChange={(event) => change({ checkFreeSpace: event.target.checked })}
                />
                {tr("Enable space check before backup (2gb)")}
              </label>
              <FrozenCheck
                checked={view.checkUpdates}
                label={tr("Check for updates on startup (via GitHub Releases)")}
                tooltip={tooltip()}
              />
            </div>
          </fieldset>
          <fieldset className="group sub-group">
            <legend>{tr("UI Settings")}</legend>
            <div className="settings-box">
              <FrozenCheck checked={view.globalDrag} label={tr("Enable global mouse drag-to-show effect")} tooltip={tooltip()} />
              <label className="check-row">
                <input type="checkbox" checked={view.shortenPaths} onChange={(event) => change({ shortenPaths: event.target.checked })} />
                {tr("Shorten save paths in selection dialogs")}
              </label>
            </div>
          </fieldset>

          <fieldset className="group sub-group">
            <legend>{tr("System Tray")}</legend>
            <div className="settings-box">
              <label className="check-row" title={trayTooltip}>
                <input
                  type="checkbox"
                  checked={tray}
                  disabled={view.periodicSync}
                  onChange={(event) => void switchTray(event.target.checked)}
                />
                {tr("Minimize to tray on close")}
              </label>
              {autostart?.problem?.code !== "autostartUnsupported" && (
                <label className="check-row" title={startTooltip}>
                  <input
                    type="checkbox"
                    checked={startOn}
                    disabled={!startReal || autostart?.problem !== null}
                    onChange={(event) => setStartChoice(event.target.checked)}
                  />
                  {WINDOWS ? tr("Start with Windows (minimized to tray)") : tr("Start on login (minimized to tray)")}
                </label>
              )}
            </div>
          </fieldset>
          <fieldset className="group sub-group">
            <legend>{tr("Profile Appearance")}</legend>
            <div className="settings-box">
              <label className="check-row">
                <input
                  type="checkbox"
                  checked={view.showProfileIcons}
                  onChange={(event) => change({ showProfileIcons: event.target.checked })}
                />
                {tr("Show game icons in profile list")}
              </label>
            </div>
          </fieldset>
        </div>

        <div className="panel-buttons">
          <LanguageButton language={currentLanguage()} onClick={() => setSelector(true)} />
          <span className="panel-stretch" />
          <button type="button" className="panel-button" onClick={() => onDone(null)}>
            {tr("Exit")}
          </button>
          <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
            {tr("Save")}
          </button>
        </div>
      </div>
      {selector && (
        <LanguageSelector
          savedChoice={view.language || AUTO}
          onChoose={(code) => void chooseLanguage(code)}
          onClose={() => setSelector(false)}
        />
      )}
    </fieldset>
  );
}
