// FirstLaunchDialog.tsx — the settings of the first launch (3.x
// dialogs/settings_dialog.py with `is_initial_setup`). When the chosen
// backup folder already holds a configuration, it is taken instead of the
// settings shown here.
//
// Differences from 3.x: the language can be chosen here, and it changes at
// once; the check for updates is shown, so nobody contacts GitHub without
// having seen it; a found configuration is one with both files readable
// (3.x looked only at their names).

import { useEffect, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type SettingsView } from "../api/types";
import { errorBox } from "../common/errors";
import { AUTO, currentLanguage, tr } from "../common/i18n";
import { LanguageButton, LanguageSelector } from "../gui_components/LanguageSelector";
import { Dialog, type MessageOptions } from "./Dialog";
import { BackupRows, PortableRow, UpdatesRow } from "./SettingsDialog";
import { editOf, saveWithQuestions } from "./settingsSave";

/** The typed folder is looked at when the typing pauses. */
const LOOK_AFTER_MS = 250;

interface Props {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** Uses another language from now on ("auto" or a code). */
  onLanguage: (choice: string) => Promise<void>;
  /** Something was saved. */
  onDone: () => void;
}

export function FirstLaunchDialog({ service, ask, onLanguage, onDone }: Props) {
  const [view, setView] = useState<SettingsView | null>(null);
  const [language, setLanguage] = useState<string | null>(null);
  const [selector, setSelector] = useState(false);
  const [saving, setSaving] = useState(false);
  /** The last folder looked at, and whether a configuration is there. */
  const [found, setFound] = useState({ folder: "", there: false });
  const folder = view?.backupBaseDir ?? "";

  useEffect(() => {
    let live = true;
    service.settingsForEdit().then(
      (loaded) => live && setView({ ...loaded, portable: false, portableAvailable: true }),
      (error) => void service.logMessage("error", `first launch: ${asErrorView(error).message}`),
    );
    return () => {
      live = false;
    };
  }, [service]);

  useEffect(() => {
    if (!folder.trim()) return;
    let live = true;
    const timer = setTimeout(() => {
      service.hasConfiguration(folder).then(
        (there) => live && setFound({ folder, there }),
        () => {},
      );
    }, LOOK_AFTER_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [service, folder]);

  if (!view) return null;
  const restores = found.there && found.folder === folder;
  const change = (patch: Partial<SettingsView>) => setView({ ...view, ...patch });

  const browse = async () => {
    const picked = await service.pickFolder(tr("Select Base Folder for Backups"), folder.trim() || null).catch(() => null);
    if (picked) change({ backupBaseDir: picked });
  };

  const save = async () => {
    setSaving(true);
    try {
      const done = await saveWithQuestions(
        editOf(view),
        (settings) =>
          service.answerStartup({ kind: "save", setup: { settings, language, portable: view.portable, restore: restores } }),
        ask,
      );
      if (done) onDone();
    } finally {
      setSaving(false);
    }
  };

  const cancel = async () => {
    if (saving) return;
    const answer = await ask({
      title: tr("Default Settings"),
      text: tr("Nothing was saved yet. <b>Go on with the default settings?</b>"),
      rich: true,
      icon: "question",
      buttons: [
        { id: "yes", label: tr("Yes"), isDefault: true },
        { id: "back", label: tr("Back"), reject: true },
        { id: "quit", label: tr("Quit") },
      ],
    });
    if (answer === "quit") {
      await service.quit();
    } else if (answer === "yes") {
      setSaving(true);
      try {
        await service.answerStartup({ kind: "defaults" });
        onDone();
      } catch (error) {
        await ask({
          title: tr("Save Error"),
          text: errorBox(asErrorView(error)),
          rich: true,
          icon: "critical",
        });
      } finally {
        setSaving(false);
      }
    }
  };

  return (
    <Dialog title={tr("Application Settings")} onClose={() => void cancel()} width={680} className="cloud-dialog first-launch">
      <div className="set-page">
        <BackupRows view={view} change={change} browse={() => void browse()} locked={restores} />
        <PortableRow view={view} change={change} locked={restores} />
        <UpdatesRow view={view} change={change} locked={restores} />
      </div>
      <div className="found-configuration" role="status">
        {restores && tr("✓ Existing configuration found! Your profiles and settings will be restored automatically.")}
      </div>
      <div className="dialog-buttons">
        <LanguageButton language={currentLanguage()} onClick={() => setSelector(true)} />
        <span className="update-stretch" />
        <button type="button" className="save-button" onClick={() => void save()} disabled={saving}>
          {/* "&&" is how Qt writes one "&". */}
          {restores ? tr("Restore && Continue").replace("&&", "&") : tr("Save")}
        </button>
        <button type="button" onClick={() => void cancel()} disabled={saving}>
          {tr("Cancel")}
        </button>
      </div>
      {selector && (
        <LanguageSelector
          savedChoice={language ?? (view.language || AUTO)}
          atOnce
          onChoose={(code) => {
            setSelector(false);
            setLanguage(code);
            void onLanguage(code);
          }}
          onClose={() => setSelector(false)}
        />
      )}
    </Dialog>
  );
}
