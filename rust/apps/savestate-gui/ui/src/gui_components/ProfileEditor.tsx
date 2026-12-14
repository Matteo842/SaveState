// ProfileEditor.tsx — "Edit Profile", shown in place of the profile list
// (3.x builds it in SaveState_gui.py `profile_editor_group`, fills it in
// `show_profile_editor` and saves it in gui_handlers.py
// `handle_profile_edit_save`). Same fields, sizes and messages as 3.4
// (08-ui-ux.md §6).
//
// 4.0 saves name, save path and the profile's own backup settings. The
// icon and the automatic backup are shown as they are in the profile but
// cannot be changed yet ("Not Implemented"): their engine pieces (icon
// extraction, scheduler, process list, cloud) are later steps.

import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Service } from "../api/service";
import type { OverridesView, ProfileEditView } from "../api/types";
import { asErrorView } from "../api/types";
import { tr } from "../common/i18n";
import type { MessageOptions } from "../dialogs/Dialog";
import overridesIllustration from "@icons/overrides_illustration.png";
import autoBackupIllustration from "@icons/auto_backup_illustration.png";
import { FileGlyph, Icon } from "./svg_icons";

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
  /** Browser preview: the fake letter icon (the real icons are not in 4.0 yet). */
  icon: (size: number) => ReactNode;
  notPorted: string;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  /** Saved: the (new) name of the profile. Cancelled: null. */
  onDone: (savedName: string | null) => void;
}

/** A disabled control with the "Not Implemented" tooltip (a disabled
 *  element shows no tooltip of its own, so the wrapper carries it). */
function NotPorted({ tooltip, children, className }: { tooltip: string; children: ReactNode; className?: string }) {
  return (
    <span className={`not-ported ${className ?? ""}`} title={tooltip}>
      {children}
    </span>
  );
}

/** A QSpinBox: whole numbers in [min, max]. Typing is free; the value is
 *  clamped when the field loses focus (as Qt does). */
export function SpinBox({
  value,
  min,
  max,
  onChange,
  className,
}: {
  value: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
  className?: string;
}) {
  const [text, setText] = useState(String(value));
  // A new value from outside replaces the text (React "previous value" pattern).
  const [shown, setShown] = useState(value);
  if (shown !== value) {
    setShown(value);
    setText(String(value));
  }
  const clamp = (number: number) => Math.min(max, Math.max(min, Math.round(number)));
  return (
    <input
      type="number"
      className={`text-input spin-input ${className ?? ""}`}
      min={min}
      max={max}
      value={text}
      onChange={(event) => {
        setText(event.target.value);
        const number = Number(event.target.value);
        if (event.target.value !== "" && Number.isFinite(number) && number >= min && number <= max) onChange(Math.round(number));
      }}
      onBlur={() => {
        const number = Number(text);
        const fixed = text === "" || !Number.isFinite(number) ? value : clamp(number);
        setText(String(fixed));
        if (fixed !== value) onChange(fixed);
      }}
    />
  );
}

export function ProfileEditor({ service, profileId, showIcon, icon, notPorted, ask, addLog, onDone }: Props) {
  const [view, setView] = useState<ProfileEditView | null>(null);
  const [name, setName] = useState("");
  const [path, setPath] = useState("");
  const [warning, setWarning] = useState<ProfileEditView["pathWarning"]>(null);
  const [overrides, setOverrides] = useState<OverridesView | null>(null);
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
      })
      .catch((error) => {
        log(`edit profile: ${asErrorView(error).message}`);
        if (live) close(null);
      });
    return () => {
      live = false;
    };
  }, [service, profileId]);

  if (!view || !overrides) return <fieldset className="group panel-group" />;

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
      const saved = await service.updateProfile({ id: view.id, name, path, overrides });
      onDone(saved);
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
        default:
          addLog(`edit profile: ${problem.message}`);
          await ask({ title: tr("Save Error"), text: tr("Unable to save the profiles file."), icon: "critical" });
      }
    } finally {
      setSaving(false);
    }
  };

  const auto = view.autoBackup;
  const isProcess = auto.mode === "process_close";
  // The interval in the largest whole unit (3.x `_load_auto_backup_into_editor`).
  const [intervalValue, intervalUnit] =
    auto.intervalMinutes % 1440 === 0
      ? [auto.intervalMinutes / 1440, "1440"]
      : auto.intervalMinutes % 60 === 0
        ? [auto.intervalMinutes / 60, "60"]
        : [auto.intervalMinutes, "1"];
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
          <div className="editor-row icon-row">
            <span className="field-label">{tr("Icon:")}</span>
            <div className="icon-preview">{icon(48) ?? <FileGlyph size={40} />}</div>
            <NotPorted
              tooltip={`${tr(
                "Pick a custom image (PNG, JPG, ICO, BMP, WEBP, SVG) or steal the icon from a program / shortcut (.exe, .dll, .lnk, .desktop, .AppImage)",
              )}\n${notPorted}`}
            >
              <button type="button" className="panel-button icon-button" disabled>
                {tr("Change Icon...")}
              </button>
            </NotPorted>
            <NotPorted tooltip={`${tr("Remove the custom icon and use the automatically detected one")}\n${notPorted}`}>
              <button type="button" className="panel-button icon-button" disabled>
                {tr("Reset")}
              </button>
            </NotPorted>
          </div>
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

        <NotPorted tooltip={notPorted} className="check-row-slot">
          <label className="check-row">
            <input type="checkbox" checked={auto.enabled} disabled readOnly />
            {tr("Enable automatic backup")}
          </label>
        </NotPorted>
        <fieldset className="group sub-group dimmed" disabled title={notPorted}>
          <legend>{tr("Automatic Backup")}</legend>
          <div className="sub-body">
            <div className="form-grid auto-grid">
              <span className="field-label">{tr("Trigger:")}</span>
              <div className="half-field">
                <select className="combo" value={auto.mode} disabled>
                  <option value="process_close">{tr("When the game is closed")}</option>
                  <option value="interval_changed">{tr("When save files change")}</option>
                  <option value="interval_fixed">{tr("On a fixed schedule")}</option>
                </select>
              </div>
              {isProcess ? (
                <>
                  <span className="field-label">{tr("Game process:")}</span>
                  <div className="process-row">
                    <input className="text-input combo-like" value={auto.processNames.join(", ")} disabled readOnly />
                    <button type="button" className="panel-button" disabled>
                      {tr("Refresh")}
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <span className="field-label">{auto.mode === "interval_changed" ? tr("Check every:") : tr("Back up every:")}</span>
                  <div className="interval-row">
                    <input type="number" className="text-input spin-input interval-input" value={intervalValue} disabled readOnly />
                    <select className="combo unit-combo" value={intervalUnit} disabled>
                      <option value="1">{tr("Minutes")}</option>
                      <option value="60">{tr("Hours")}</option>
                      <option value="1440">{tr("Days")}</option>
                    </select>
                  </div>
                </>
              )}
              <label className="check-row form-span">
                <input type="checkbox" checked={auto.syncOnline} disabled readOnly />
                {tr("Sync backups online (upload to cloud)")}
              </label>
            </div>
            <img className="illustration" src={autoBackupIllustration} width={104} height={104} alt="" />
          </div>
        </fieldset>

        <div className="panel-stretch" />
        <div className="panel-buttons">
          <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
            {tr("Save")}
          </button>
          <button type="button" className="panel-button" onClick={() => onDone(null)}>
            {tr("Cancel")}
          </button>
        </div>
      </div>
    </fieldset>
  );
}
