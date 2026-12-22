// ProfileEditor.tsx — "Edit Profile", shown in place of the profile list
// (3.x builds it in SaveState_gui.py `profile_editor_group`, fills it in
// `show_profile_editor` and saves it in gui_handlers.py
// `handle_profile_edit_save`). Same fields, sizes and messages as 3.4
// (08-ui-ux.md §6).
//
// The "Automatic Backup" part is in AutoBackupBox.tsx.

import { useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { IconChange, OverridesView, ProfileEditView } from "../api/types";
import { asErrorView } from "../api/types";
import { tr } from "../common/i18n";
import type { MessageOptions } from "../dialogs/Dialog";
import overridesIllustration from "@icons/overrides_illustration.png";
import { type AutoBackupDraft, AutoBackupBox, intervalParts, MIN_INTERVAL_WITH_SYNC, toEdit } from "./AutoBackupBox";
import { IconRow } from "./ProfileIcon";
import { SpinBox } from "./SpinBox";
import { Icon } from "./svg_icons";

/** Max source size choices (3.x `override_size_options`, same as Settings). */
export function sizeOptions(current: number): { label: string; value: number }[] {
  const options = [
    { label: "50 MB", value: 50 },
    { label: "100 MB", value: 100 },
    { label: "250 MB", value: 250 },
    { label: "500 MB", value: 500 },
    { label: "1 GB (1024 MB)", value: 1024 },
    { label: "2 GB (2048 MB)", value: 2048 },
    { label: "5 GB (5120 MB)", value: 5120 },
    { label: tr("No Limit"), value: -1 },
  ];
  // 3.x showed 500 MB for any other value and saved it on Save, so the
  // default 200 MB silently became 500 MB. 4.0 lists the value as it is.
  if (!options.some((option) => option.value === current)) {
    options.splice(
      options.findIndex((option) => option.value > current || option.value === -1),
      0,
      { label: `${current} MB`, value: current },
    );
  }
  return options;
}

interface Props {
  service: Service;
  profileId: string;
  showIcon: boolean;
  /** `icon` of its row in the table. */
  iconKey: string | null;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  /** Saved: the (new) name of the profile, and more to say in the status
   *  bar. Cancelled: null. */
  onDone: (savedName: string | null, extra?: string) => void;
}

export function ProfileEditor({ service, profileId, showIcon, iconKey, ask, addLog, onDone }: Props) {
  const [view, setView] = useState<ProfileEditView | null>(null);
  const [name, setName] = useState("");
  const [path, setPath] = useState("");
  const [warning, setWarning] = useState<ProfileEditView["pathWarning"]>(null);
  const [overrides, setOverrides] = useState<OverridesView | null>(null);
  const [auto, setAuto] = useState<AutoBackupDraft | null>(null);
  const [icon, setIcon] = useState<IconChange | null>(null);
  const [saving, setSaving] = useState(false);
  // The latest callbacks, so loading runs once per profile (MainWindow
  // passes new arrows at each render).
  const callbacks = useRef({ onDone, addLog });
  useEffect(() => {
    callbacks.current = { onDone, addLog };
  });

  useEffect(() => {
    let live = true;
    const { onDone: close, addLog: log } = callbacks.current;
    service
      .profileForEdit(profileId)
      .then((loaded) => {
        if (!live) return;
        setView(loaded);
        setName(loaded.name);
        setPath(loaded.path);
        setWarning(loaded.pathWarning);
        setOverrides(loaded.overrides);
        const { enabled, mode, intervalMinutes, processNames, syncOnline } = loaded.autoBackup;
        const { value, unit } = intervalParts(intervalMinutes);
        setAuto({
          enabled,
          mode,
          intervalValue: value,
          intervalUnit: unit,
          processText: processNames.join(", ") || (loaded.detectedProcess ?? ""),
          syncOnline,
        });
      })
      .catch((error) => {
        log(`edit profile: ${asErrorView(error).message}`);
        if (live) close(null);
      });
    return () => {
      live = false;
    };
  }, [service, profileId]);

  if (!view || !overrides || !auto) return <fieldset className="group panel-group" />;

  const change = (patch: Partial<OverridesView>) => setOverrides({ ...overrides, ...patch });
  const browse = async () => {
    const picked = await service.pickFolder(tr("Select Save Folder"), path.trim() || null).catch(() => null);
    if (picked) {
      setPath(picked);
      setWarning(null);
    }
  };

  const save = async () => {
    setSaving(true);
    try {
      const autoBackup = toEdit(auto);
      const saved = await service.updateProfile({ id: view.id, name, path, overrides, autoBackup, icon });
      // The service never saves less than this with the online sync on.
      const raised =
        auto.enabled &&
        auto.syncOnline &&
        auto.mode !== "process_close" &&
        autoBackup.intervalMinutes < MIN_INTERVAL_WITH_SYNC;
      onDone(saved, raised ? tr(" Backup interval raised to {0} minutes (minimum for online sync).", MIN_INTERVAL_WITH_SYNC) : "");
    } catch (error) {
      const problem = asErrorView(error);
      const detail = problem.details[0] ?? "";
      const warn = (title: string, text: string) => ask({ title, text, icon: "warning" });
      switch (problem.code) {
        case "invalidProfileName":
        case "profileNameEmpty":
          await warn(tr("Name Error"), tr("Invalid or empty profile name: '{0}'.", detail || name));
          break;
        case "profileExists":
          await warn(tr("Duplicate Name"), tr("A profile named '{0}' already exists.", detail));
          break;
        case "pathEmpty":
          await warn(tr("Path Error"), tr("The path cannot be empty."));
          break;
        case "pathIsRoot":
          await warn(
            tr("Path Error"),
            tr(
              "Cannot use a drive root ('{0}') as the save folder for '{1}'.\nPlease choose or create a specific subfolder.",
              detail,
              name.trim(),
            ),
          );
          break;
        case "pathNotFound":
          await warn(tr("Path Error"), tr("The specified path does not exist:\n'{0}'", detail));
          break;
        case "pathInsideBackup":
          await ask({
            title: tr("Invalid Path"),
            text: tr(
              "CRITICAL ERROR: Cannot save profile with this path!\n\nThe path is INSIDE the backup folder:\n{0}\n\nThis would cause recursive backups and data loss.\nPlease select the actual game save folder, not the backup location.",
              detail,
            ),
            icon: "critical",
          });
          break;
        case "noGameProcess":
          await warn(
            tr("Automatic Backup"),
            tr("Choose the game's program for the automatic backup: write its name or pick it from the list."),
          );
          break;
        default:
          addLog(`edit profile: ${problem.message}`);
          await ask({ title: tr("Save Error"), text: tr("Unable to save the profiles file."), icon: "critical" });
      }
    } finally {
      setSaving(false);
    }
  };

  const compressions = [
    { label: tr("standard"), value: "standard" },
    { label: tr("maximum"), value: "maximum" },
    { label: tr("stored"), value: "stored" },
  ];
  // "fast" is an old value 3.x no longer offers: shown as it is, kept on Save.
  if (!compressions.some((option) => option.value === overrides.compression)) {
    compressions.push({ label: overrides.compression, value: overrides.compression });
  }
  const pathTooltip =
    warning === "insideBackup"
      ? tr("⚠️ CRITICAL: Path is inside backup folder! This will cause recursive backups.")
      : warning === "missing"
        ? tr("⚠️ Path does not exist! The game may have been uninstalled.")
        : tr("Save game folder path");

  return (
    <fieldset className="group panel-group editor-group">
      <legend>{tr("Edit Profile")}</legend>
      <div className="panel-body editor-body">
        {showIcon && (
          <IconRow
            service={service}
            ask={ask}
            id={view.id}
            iconKey={iconKey}
            hasCustomIcon={view.hasCustomIcon}
            isGroup={false}
            change={icon}
            onChange={setIcon}
          />
        )}
        <div className="editor-row">
          <span className="field-label">{tr("Name:")}</span>
          <input className="text-input" value={name} onChange={(event) => setName(event.target.value)} />
        </div>
        <div className="editor-row">
          <span className="field-label">{tr("Save Path:")}</span>
          <input
            className={`text-input ${warning ? `path-${warning}` : ""}`}
            value={path}
            title={pathTooltip}
            onChange={(event) => {
              setPath(event.target.value);
              setWarning(null);
            }}
          />
          <button type="button" className="panel-button browse-button" onClick={() => void browse()}>
            <Icon name="openFolder" size={16} />
          </button>
        </div>

        <label className="check-row">
          <input type="checkbox" checked={overrides.enabled} onChange={(event) => change({ enabled: event.target.checked })} />
          {tr("Use profile-specific settings")}
        </label>
        <fieldset className={`group sub-group ${overrides.enabled ? "" : "dimmed"}`} disabled={!overrides.enabled}>
          <legend>{tr("Overrides")}</legend>
          <div className="sub-body">
            <div className="form-grid">
              <span className="field-label">{tr("Max backups:")}</span>
              <div className="half-field">
                <SpinBox value={overrides.maxBackups} min={1} max={999} onChange={(maxBackups) => change({ maxBackups })} />
              </div>
              <span className="field-label">{tr("Compression:")}</span>
              <div className="half-field">
                <select className="combo" value={overrides.compression} onChange={(event) => change({ compression: event.target.value })}>
                  {compressions.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </select>
              </div>
              <span className="field-label">{tr("Max source size (MB):")}</span>
              <div className="half-field">
                <select
                  className="combo"
                  value={overrides.maxSourceSizeMb}
                  onChange={(event) => change({ maxSourceSizeMb: Number(event.target.value) })}
                >
                  {sizeOptions(overrides.maxSourceSizeMb).map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </select>
              </div>
              <label className="check-row form-span">
                <input
                  type="checkbox"
                  checked={overrides.checkFreeSpace}
                  onChange={(event) => change({ checkFreeSpace: event.target.checked })}
                />
                {tr("Check free disk space before backup")}
              </label>
            </div>
            <img
              className="illustration"
              src={overridesIllustration}
              width={104}
              height={104}
              alt=""
              title={tr("Profile-specific overrides for backup limits, compression, and size.")}
            />
          </div>
        </fieldset>

        <AutoBackupBox
          service={service}
          ask={ask}
          addLog={addLog}
          draft={auto}
          onChange={(patch) => setAuto((current) => current && { ...current, ...patch })}
          detected={view.detectedProcess}
        />

        <div className="panel-stretch" />
        <div className="panel-buttons">
          <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
            {tr("Save")}
          </button>
          <button type="button" className="panel-button" data-pad-key="B" onClick={() => onDone(null)}>
            {tr("Cancel")}
          </button>
        </div>
      </div>
    </fieldset>
  );
}
