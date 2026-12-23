// SettingsDialog.tsx — "Application Settings", shown in place of the profile
// list (3.x SaveState_gui.py `settings_panel_group`, filled by
// `show_settings_panel`, saved by gui_handlers.py `handle_settings_save`).
// The first launch (FirstLaunchDialog.tsx) shows the same boxes
// (`SettingsBoxes`).
//
// 4.0 saves what its engine uses. Start at login is the real entry of the
// system, not a value of settings.json. Portable mode moves the
// configuration to the backup folder or back, so SaveState starts again
// after it. The global drag effect is shown as it is in settings.json but
// cannot be changed yet ("Not Implemented").

import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Service } from "../api/service";
import type { AutostartState, SettingsEdit, SettingsView } from "../api/types";
import { asErrorView } from "../api/types";
import { errorHtml, errorLine } from "../common/errors";
import { escapeHtml } from "../common/format";
import { AUTO, currentLanguage, resolveLanguage, tr, trFor } from "../common/i18n";
import { LanguageButton, LanguageSelector } from "../gui_components/LanguageSelector";
import { sizeOptions } from "../gui_components/ProfileEditor";
import { SpinBox } from "../gui_components/SpinBox";
import { Icon } from "../gui_components/svg_icons";
import { type MessageOptions, yesNo } from "./Dialog";
import { editOf, saveWithQuestions } from "./settingsSave";

interface Props {
  service: Service;
  notPorted: string;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  /** "Check for updates": also when the check at startup is off. */
  onCheckUpdates: () => void;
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

/** The boxes the settings panel and the first launch share. */
export function SettingsBoxes({
  view,
  change,
  browse,
  notPorted,
  locked = false,
  children,
}: {
  view: SettingsView;
  change: (patch: Partial<SettingsView>) => void;
  browse: () => void;
  /** The tooltip of the choices that are not in 4.0 yet; without it they are left out. */
  notPorted?: string;
  /** The first launch found a configuration: only the folder can change. */
  locked?: boolean;
  children?: ReactNode;
}) {
  const box = `group sub-group ${locked ? "dimmed" : ""}`;
  const compressions = [
    { label: tr("Standard (Recommended)"), value: "standard" },
    { label: tr("Maximum (Slower)"), value: "maximum" },
    { label: tr("None (Faster)"), value: "stored" },
  ];
  if (!compressions.some((option) => option.value === view.compression)) {
    compressions.push({ label: view.compression, value: view.compression });
  }
  return (
    <div className="settings-grid">
      <fieldset className="group sub-group settings-wide">
        <legend>{tr("Backup Base Path")}</legend>
        <div className="settings-box settings-row">
          <input
            className="text-input"
            value={view.backupBaseDir}
            onChange={(event) => change({ backupBaseDir: event.target.value })}
          />
          <button type="button" className="panel-button browse-wide" onClick={browse}>
            <Icon name="openFolder" size={16} />
            {tr("Browse...")}
          </button>
        </div>
      </fieldset>

      <fieldset className={box} disabled={locked}>
        <legend>{tr("Portable Mode")}</legend>
        <div className="settings-box">
          <label className="check-row" title={tr("Settings and profiles are kept in the backup folder, not on this computer.")}>
            <input
              type="checkbox"
              checked={view.portable}
              disabled={!view.portableAvailable || locked}
              onChange={(event) => change({ portable: event.target.checked })}
            />
            {tr("Use only JSONs in backup folder (.savestate)")}
          </label>
        </div>
      </fieldset>
      <fieldset className={box} disabled={locked}>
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

      <fieldset className={box} disabled={locked}>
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
      <fieldset className={box} disabled={locked}>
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

      <fieldset className={box} disabled={locked}>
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
          <label className="check-row">
            <input
              type="checkbox"
              checked={view.checkUpdates}
              onChange={(event) => change({ checkUpdates: event.target.checked })}
            />
            {tr("Check for updates on startup (via GitHub Releases)")}
          </label>
        </div>
      </fieldset>
      <fieldset className={box} disabled={locked}>
        <legend>{tr("UI Settings")}</legend>
        <div className="settings-box">
          {notPorted && (
            <FrozenCheck checked={view.globalDrag} label={tr("Enable global mouse drag-to-show effect")} tooltip={notPorted} />
          )}
          <label className="check-row">
            <input type="checkbox" checked={view.shortenPaths} onChange={(event) => change({ shortenPaths: event.target.checked })} />
            {tr("Shorten save paths in selection dialogs")}
          </label>
        </div>
      </fieldset>
      {children}
    </div>
  );
}

export function SettingsPanel({ service, notPorted, ask, addLog, onCheckUpdates, onDone }: Props) {
  const [view, setView] = useState<SettingsView | null>(null);
  const [selector, setSelector] = useState(false);
  /** As it is saved now. */
  const [saved, setSaved] = useState<SettingsView | null>(null);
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
      .then((loaded) => {
        if (!live) return;
        setView(loaded);
        setSaved(loaded);
      })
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

  if (!view || !saved) return <fieldset className="group panel-group" />;
  const change = (patch: Partial<SettingsView>) => setView({ ...view, ...patch });

  const pickBase = async () => {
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
          "<b>These profiles have automatic backup on:</b><br><br>{0}<br><br><b>Turn off automatic backup on all of them?</b>",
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
    startTooltip = errorLine(autostart.problem);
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
          text: tr("<b>Windows keeps the automatic start of SaveState turned off.</b> Turn it on in Task Manager, \"Startup\" tab."),
          rich: true,
          icon: "warning",
        });
      }
    } catch (error) {
      addLog(`autostart: ${asErrorView(error).message}`);
      await ask({ title: tr("Start on login"), text: errorHtml(asErrorView(error)), rich: true, icon: "warning" });
    }
  };

  const save = async () => {
    const portable = view.portable === saved.portable ? null : view.portable;
    // Portable: the configuration lives in the backup folder and goes with it.
    const moves = portable !== null || (view.portable && view.backupBaseDir.trim() !== saved.backupBaseDir);
    if (moves) {
      const text = view.portable
        ? tr(
            "<b>Move the settings and the profiles to the backup folder?</b>\n{0}\n\nThen SaveState starts again.",
            escapeHtml(view.backupBaseDir),
          )
        : tr(
            "<b>Move the settings and the profiles back to this computer?</b> The files in the backup folder stay as a copy.\n\nThen SaveState starts again.",
          );
      const answer = await ask({ title: tr("Portable Mode"), text, rich: true, icon: "question", buttons: yesNo(true) });
      if (answer !== "yes") return;
    }
    setSaving(true);
    try {
      const edit = { ...editOf(view), minimizeToTray: tray, disableAutoBackup };
      let restart = false;
      const first = async (wanted: SettingsEdit) => {
        restart = await service.updateSettings(wanted);
      };
      if (!(await saveWithQuestions(edit, first, ask))) return;
      await saveAutostart();
      if (portable !== null) {
        if (!(await saveWithQuestions(edit, () => service.switchPortable(portable), ask))) return;
        restart = true;
      }
      setSaved(view);
      if (restart) {
        // This window goes away when it works.
        await service.restart().catch((error) => {
          addLog(`restart: ${asErrorView(error).message}`);
          return ask({ title: tr("Portable Mode"), text: errorHtml({ code: "restart" }), rich: true, icon: "warning" });
        });
      }
      onDone(view);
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
      await ask({ title: tr("Language"), text: errorHtml(asErrorView(error)), rich: true, icon: "warning" });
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

  return (
    <fieldset className="group panel-group settings-group">
      <legend>{tr("Application Settings")}</legend>
      <div className="panel-body settings-body">
        <SettingsBoxes view={view} change={change} browse={() => void pickBase()} notPorted={notPorted}>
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
        </SettingsBoxes>

        <div className="panel-buttons">
          <LanguageButton language={currentLanguage()} onClick={() => setSelector(true)} />
          <button type="button" className="panel-button wide-button" onClick={onCheckUpdates}>
            {tr("Check for updates")}
          </button>
          <span className="panel-stretch" />
          <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
            {tr("Save")}
          </button>
          <button type="button" className="panel-button" data-pad-key="B" onClick={() => onDone(null)}>
            {tr("Exit")}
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
