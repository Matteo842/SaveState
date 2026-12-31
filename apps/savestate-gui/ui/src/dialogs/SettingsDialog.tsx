// SettingsDialog.tsx — "Application Settings", shown in place of the profile
// list (3.x SaveState_gui.py `settings_panel_group`, saved by gui_handlers.py
// `handle_settings_save`). The options are in sections (SettingsPages.tsx);
// Save saves all of them. The first launch (FirstLaunchDialog.tsx) shows the
// rows that matter there.
//
// 4.0 saves what its engine uses. Start at login is the real entry of the
// system, not a value of settings.json. Portable mode moves the
// configuration to the backup folder or back, so SaveState starts again
// after it.

import { useCallback, useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { AutostartState, SettingsEdit, SettingsView, ThemesInUse } from "../api/types";
import { asErrorView } from "../api/types";
import { errorHtml, errorLine } from "../common/errors";
import { escapeHtml } from "../common/format";
import { logLine } from "../common/log";
import { choiceOf, DARK, LIGHT, type ThemeChoice, themeName, themeOf } from "../common/theme";
import type { Theme } from "../common/themeFile";
import { AUTO, currentLanguage, resolveLanguage, tr, trFor } from "../common/i18n";
import { LanguageButton, LanguageSelector } from "../gui_components/LanguageSelector";
import { sizeOptions } from "../gui_components/ProfileEditor";
import { SaveListRows } from "../gui_components/SaveListRows";
import { SettingRow, SettingsPages, SwitchRow } from "../gui_components/SettingsPages";
import { SpinBox } from "../gui_components/SpinBox";
import { Icon } from "../gui_components/svg_icons";
import { copyOf, type Edited, ThemeEditor } from "../gui_components/ThemeEditor";
import { ThemesPage } from "../gui_components/ThemesPage";
import { type MessageOptions, yesNo } from "./Dialog";
import { editOf, saveWithQuestions } from "./settingsSave";
import { deleteTheme, exportTheme, importThemes, writeTheme } from "./userThemes";

interface Props {
  service: Service;
  version: string;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  /** The saved themes, and the one being tried in "Themes" (null: none). */
  themes: ThemeChoice;
  triedTheme: Theme | null;
  onTryTheme: (theme: Theme | null) => void;
  onSaveTheme: (theme: Theme) => Promise<void>;
  /** A theme of the user changed or is gone: what is in use now. */
  onThemesInUse: (inUse: ThemesInUse) => void;
  /** The editor of the themes takes the place of the settings: only its own
   *  buttons close it. `look`: it shows the Home for a moment. */
  onThemeEditor: (state: "closed" | "open" | "look") => void;
  /** "Check for updates": also when the check at startup is off. */
  onCheckUpdates: () => void;
  /** The saved values, or null for Cancel. */
  onDone: (saved: SettingsView | null) => void;
}

const WINDOWS = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

interface RowsProps {
  view: SettingsView;
  change: (patch: Partial<SettingsView>) => void;
}

/** The section "Backup". The first launch shows it too. */
export function BackupRows({ view, change, browse, locked = false }: RowsProps & { browse: () => void; locked?: boolean }) {
  const compressions = [
    { label: tr("Standard (Recommended)"), value: "standard" },
    { label: tr("Maximum (Slower)"), value: "maximum" },
    { label: tr("None (Faster)"), value: "stored" },
  ];
  if (!compressions.some((option) => option.value === view.compression)) {
    compressions.push({ label: view.compression, value: view.compression });
  }
  return (
    <>
      <SettingRow
        title={tr("Backup Base Path")}
        below={
          <>
            <input
              className="text-input"
              aria-label={tr("Backup Base Path")}
              value={view.backupBaseDir}
              onChange={(event) => change({ backupBaseDir: event.target.value })}
            />
            <button type="button" className="panel-button" onClick={browse}>
              <Icon name="openFolder" size={16} />
              {tr("Browse...")}
            </button>
          </>
        }
      />
      {/* The first launch found a configuration: only the folder can change. */}
      <fieldset className="set-fields" disabled={locked}>
        <SettingRow
          title={tr("Maximum Number of Backups per Profile")}
          hint={tr("Then the oldest one is deleted. Locked backups stay.")}
        >
          <SpinBox
            className="set-number"
            value={view.maxBackups}
            min={1}
            max={99}
            onChange={(maxBackups) => change({ maxBackups })}
          />
        </SettingRow>
        <SettingRow title={tr("Maximum Source Size for Backup")} hint={tr("Bigger saves are not backed up.")}>
          <select
            className="combo set-combo"
            value={view.maxSourceSizeMb}
            onChange={(event) => change({ maxSourceSizeMb: Number(event.target.value) })}
          >
            {sizeOptions(view.maxSourceSizeMb).map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </SettingRow>
        <SettingRow title={tr("Backup Compression (.zip)")}>
          <select
            className="combo set-combo"
            value={view.compression}
            onChange={(event) => change({ compression: event.target.value })}
          >
            {compressions.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </SettingRow>
        <SwitchRow
          title={tr("Enable space check before backup (2gb)")}
          checked={view.checkFreeSpace}
          onChange={(checkFreeSpace) => change({ checkFreeSpace })}
        />
      </fieldset>
    </>
  );
}

export function PortableRow({ view, change, locked = false }: RowsProps & { locked?: boolean }) {
  return (
    <SwitchRow
      title={tr("Portable Mode")}
      hint={
        view.portableAvailable
          ? tr("Settings and profiles are kept in the backup folder, not on this computer.")
          : tr("Not available: SaveState was started with {0}.", "--config-dir")
      }
      checked={view.portable}
      disabled={!view.portableAvailable || locked}
      onChange={(portable) => change({ portable })}
    />
  );
}

export function UpdatesRow({ view, change, locked = false }: RowsProps & { locked?: boolean }) {
  return (
    <SwitchRow
      title={tr("Check for updates on startup (via GitHub Releases)")}
      checked={view.checkUpdates}
      disabled={locked}
      onChange={(checkUpdates) => change({ checkUpdates })}
    />
  );
}

export function SettingsPanel({
  service,
  version,
  ask,
  addLog,
  themes,
  triedTheme,
  onTryTheme,
  onSaveTheme,
  onThemesInUse,
  onThemeEditor,
  onCheckUpdates,
  onDone,
}: Props) {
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
  /** The editor of the themes is open. The rest of the settings waits as it is. */
  const [edited, setEdited] = useState<Edited | null>(null);
  /** The section open when the editor closes. */
  const [backFromEditor, setBackFromEditor] = useState(false);
  const [themesBusy, setThemesBusy] = useState(false);
  const look = useCallback((on: boolean) => onThemeEditor(on ? "look" : "open"), [onThemeEditor]);
  /** `themes`, also in the middle of a step that changed them. */
  const latestThemes = useRef(themes);
  useEffect(() => {
    latestThemes.current = themes;
  }, [themes]);
  const callbacks = useRef({ onDone, addLog, onTryTheme });
  useEffect(() => {
    callbacks.current = { onDone, addLog, onTryTheme };
  });
  // Cancel, the gear, anything that closes the panel: a theme only tried goes
  // away with it. After Save there is nothing to take back.
  useEffect(() => () => callbacks.current.onTryTheme(null), []);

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
  let trayHint = tr("Automatic backup and periodic sync need it.");
  if (view.periodicSync) {
    trayHint = tr("Forced ON because Periodic Sync is enabled in Cloud settings");
  } else if (autoProfiles.length > 0) {
    const names = autoProfiles.slice(0, 4).join(", ");
    trayHint = tr(
      "Automatic backup is on for: {0}. Turning this off turns it off there too.",
      autoProfiles.length > 4 ? `${names}, +${autoProfiles.length - 4}` : names,
    );
  }

  const startReal = autostart?.view ?? null;
  const startOn = startChoice ?? startReal?.on ?? false;
  let startHint = "";
  if (autostart?.problem?.code === "notWithSandbox" || autostart?.problem?.code === "outsideSandbox") {
    startHint = tr("This is a test configuration: the real startup entry stays as it is.");
  } else if (autostart?.problem) {
    startHint = errorLine(autostart.problem);
  } else if (startReal?.otherProgram) {
    startHint = tr("Now another copy of SaveState starts:\n{0}", startReal.entry);
  } else if (startReal?.turnedOffBySystem) {
    startHint = tr("Windows keeps this entry turned off: turn it on in Task Manager, \"Startup\" tab.");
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

  const savedTheme = themeOf(themes);
  const tryTheme = (theme: Theme) => {
    logLine("info", `Theme shown: ${theme.id}${theme === savedTheme ? "" : " (not saved yet)"}`);
    onTryTheme(theme === savedTheme ? null : theme);
  };
  const currentTheme = triedTheme ?? savedTheme;

  const themeDeps = {
    service,
    ask,
    onInUse: (inUse: ThemesInUse) => {
      latestThemes.current = choiceOf(inUse);
      onThemesInUse(inUse);
    },
  };
  /** One at a time: the system window can stay open. */
  const themeWork = async (work: () => Promise<void>) => {
    setThemesBusy(true);
    await work().finally(() => setThemesBusy(false));
  };
  const openEditor = (what: Edited) => {
    setEdited(what);
    onThemeEditor("open");
  };
  const themeActions = {
    create: () => openEditor({ theme: copyOf(currentTheme), isNew: true }),
    edit: () => openEditor({ theme: currentTheme, isNew: false }),
    exportFile: () => void themeWork(() => exportTheme(themeDeps, currentTheme)),
    importFiles: () =>
      void themeWork(async () => {
        const last = await importThemes(themeDeps);
        if (last) showWritten(last);
      }),
    remove: () =>
      void themeWork(async () => {
        const used = themes[currentTheme.base] === currentTheme.id;
        const back = used ? themeName(currentTheme.base === "dark" ? DARK : LIGHT) : null;
        if (await deleteTheme(themeDeps, currentTheme, back)) onTryTheme(null);
      }),
  };
  /** Made, changed or imported just now: on screen at once. When it is the
   *  one in use the window already follows its file. */
  const showWritten = (theme: Theme) => {
    const { side, [side]: id } = latestThemes.current;
    onTryTheme(theme.base === side && theme.id === id ? null : theme);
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
      if (triedTheme) await onSaveTheme(triedTheme);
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
    } catch (error) {
      // Only the theme gets here: the others tell their own problems.
      await ask({ title: tr("Save Error"), text: errorHtml(asErrorView(error)), rich: true, icon: "warning" });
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
    setSaved({ ...saved, language: choice });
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

  if (edited) {
    return (
      <ThemeEditor
        service={service}
        ask={ask}
        edited={edited}
        onSave={async (theme) => {
          await writeTheme(themeDeps, theme);
          showWritten(theme);
        }}
        onLook={look}
        onClose={() => {
          setEdited(null);
          setBackFromEditor(true);
          onThemeEditor("closed");
        }}
      />
    );
  }

  const rows = { view, change };
  const changed =
    JSON.stringify(view) !== JSON.stringify(saved) || disableAutoBackup || triedTheme !== null || (startReal !== null && startOn !== startReal.on);
  return (
    <SettingsPages
      title={tr("Application Settings")}
      changed={changed}
      startAt={backFromEditor ? "themes" : undefined}
      railFoot={
        <>
          <LanguageButton language={currentLanguage()} onClick={() => setSelector(true)} />
          {selector && (
            <LanguageSelector
              savedChoice={view.language || AUTO}
              onChoose={(code) => void chooseLanguage(code)}
              onClose={() => setSelector(false)}
            />
          )}
        </>
      }
      pages={[
        { id: "backup", title: tr("Backup"), content: <BackupRows {...rows} browse={() => void pickBase()} /> },
        {
          id: "general",
          title: tr("General"),
          content: (
            <>
              {autostart?.problem?.code !== "autostartUnsupported" && (
                <SwitchRow
                  title={WINDOWS ? tr("Start with Windows (minimized to tray)") : tr("Start on login (minimized to tray)")}
                  hint={startHint}
                  checked={startOn}
                  disabled={!startReal || autostart?.problem !== null}
                  onChange={setStartChoice}
                />
              )}
              <SwitchRow
                title={tr("Minimize to tray on close")}
                hint={trayHint}
                checked={tray}
                disabled={view.periodicSync}
                onChange={(on) => void switchTray(on)}
              />
              <PortableRow {...rows} />
            </>
          ),
        },
        {
          id: "interface",
          title: tr("UI Settings"),
          content: (
            <>
              <SwitchRow
                title={tr("Show game icons in profile list")}
                checked={view.showProfileIcons}
                onChange={(showProfileIcons) => change({ showProfileIcons })}
              />
              <SwitchRow
                title={tr("Shorten save paths in selection dialogs")}
                checked={view.shortenPaths}
                onChange={(shortenPaths) => change({ shortenPaths })}
              />
            </>
          ),
        },
        { id: "games", title: tr("Find Games"), content: <SaveListRows service={service} /> },
        {
          id: "themes",
          title: tr("Themes"),
          content: (
            <ThemesPage
              choice={themes}
              current={currentTheme}
              inUse={triedTheme === null}
              onChoose={tryTheme}
              actions={themeActions}
              busy={themesBusy || saving}
            />
          ),
        },
        {
          id: "updates",
          title: tr("Updates"),
          content: (
            <>
              <SettingRow title={`SaveState ${version}`}>
                <button type="button" className="panel-button" onClick={onCheckUpdates}>
                  {tr("Check for updates")}
                </button>
              </SettingRow>
              <UpdatesRow {...rows} />
            </>
          ),
        },
      ]}
    >
      <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
        {tr("Save")}
      </button>
      <button type="button" className="panel-button" data-pad-key="B" onClick={() => onDone(null)}>
        {tr("Cancel")}
      </button>
    </SettingsPages>
  );
}
