// GroupDialog.tsx — the group dialogs of dialogs/group_dialog.py:
// GroupMemberSelectionDialog (which members of a group to restore) and
// GroupDialog (create or edit a group).

import { useMemo, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type GroupEditView, type IconChange, type ProfileRow } from "../api/types";
import { errorBox, errorLine } from "../common/errors";
import { tr } from "../common/i18n";
import { logLine } from "../common/log";
import { sizeOptions } from "../gui_components/ProfileEditor";
import { SpinBox } from "../gui_components/SpinBox";
import { IconRow } from "../gui_components/ProfileIcon";
import { Dialog, type MessageOptions } from "./Dialog";

interface Props {
  group: ProfileRow;
  onDone: (members: string[] | null) => void;
}

/** Resolves with the chosen member ids, or null. */
export function GroupMemberSelectionDialog({ group, onDone }: Props) {
  const [checked, setChecked] = useState<string[]>(group.members.map((member) => member.id));
  const toggle = (id: string) =>
    setChecked((now) => (now.includes(id) ? now.filter((other) => other !== id) : [...now, id]));
  return (
    <Dialog title={tr("Restore from Group: {0}", group.name)} onClose={() => onDone(null)} width={400}>
      <div className="dialog-label pre">
        {tr("The group '{0}' contains {1} profiles.\nSelect which profiles to restore:", group.name, group.members.length)}
      </div>
      <div className="list-box check-list">
        {group.members.map((member) => (
          <label key={member.id} className="check-item" title={member.unsupported ? errorLine({ code: "handlerMissing" }) : undefined}>
            <input type="checkbox" checked={checked.includes(member.id)} onChange={() => toggle(member.id)} />
            <span>{member.name}</span>
          </label>
        ))}
      </div>
      <div className="dialog-row">
        <button type="button" onClick={() => setChecked(group.members.map((member) => member.id))}>
          {tr("Select All")}
        </button>
        <button type="button" onClick={() => setChecked([])}>
          {tr("Select None")}
        </button>
      </div>
      <div className="dialog-buttons">
        <button
          type="button"
          className="save-button"
          disabled={checked.length === 0}
          onClick={() => onDone(group.members.map((member) => member.id).filter((id) => checked.includes(id)))}
        >
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}

/** The members first, then the others, each part by name (3.x). */
export function memberOrder<T extends { id: string; name: string }>(profiles: T[], checked: string[]): T[] {
  const byName = (a: T, b: T) => a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  return [
    ...profiles.filter((profile) => checked.includes(profile.id)).sort(byName),
    ...profiles.filter((profile) => !checked.includes(profile.id)).sort(byName),
  ];
}

interface GroupDialogProps {
  service: Service;
  /** From `groupForEdit`: a group to edit, or the values for a new one. */
  view: GroupEditView;
  /** New group: the profiles selected in the table. */
  preselected: string[];
  showIcon: boolean;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** `status` = the text for the status bar; null when cancelled. */
  onDone: (result: { name: string; status: string } | null) => void;
}

export function GroupDialog({ service, view, preselected, showIcon, ask, onDone }: GroupDialogProps) {
  const editing = view.group !== null;
  const [name, setName] = useState(view.name);
  const [checked, setChecked] = useState<string[]>(() =>
    view.profiles.filter((profile) => (editing ? profile.member : preselected.includes(profile.id))).map((profile) => profile.id),
  );
  const [icon, setIcon] = useState<IconChange | null>(null);
  const [settings, setSettings] = useState(view.settings);
  const [saving, setSaving] = useState(false);
  const profiles = useMemo(() => memberOrder(view.profiles, checked), [view.profiles, checked]);

  const trimmed = name.trim();
  const taken = view.takenNames.includes(trimmed);
  const count = checked.length;
  const [state, message] = taken
    ? ["error", tr("A profile named '{0}' already exists", trimmed)]
    : count === 0
      ? ["error", tr("Select at least 1 profile")]
      : count === 1
        ? ["warning", tr("1 profile selected (consider adding more)")]
        : ["good", tr("{0} profiles selected", count)];

  const save = async () => {
    setSaving(true);
    // In the order of the list, as 3.x.
    const members = profiles.filter((profile) => checked.includes(profile.id)).map((profile) => profile.id);
    try {
      if (view.group !== null) {
        // Settings that are off and stay off are not touched.
        const changed = settings.enabled || view.settings.enabled;
        await service.updateGroup({ group: view.group, name: trimmed, members, settings: changed ? settings : null, icon });
        onDone({
          name: trimmed,
          status: tr("Updated group '{0}'{1}", trimmed, settings.enabled ? tr(" (settings updated)") : ""),
        });
      } else {
        await service.createGroup({ name: trimmed, members, settings: null, icon });
        onDone({ name: trimmed, status: tr("Created group '{0}' with {1} profiles{2}", trimmed, members.length, "") });
      }
    } catch (error) {
      const problem = asErrorView(error);
      logLine("error", `group: ${problem.message}`);
      await ask({
        title: editing ? tr("Group Update Failed") : tr("Group Creation Failed"),
        text: errorBox(problem),
        rich: true,
        icon: "warning",
      });
      setSaving(false);
    }
  };

  const compressions = [
    { label: tr("Standard (Recommended)"), value: "standard" },
    { label: tr("Maximum (Slower)"), value: "maximum" },
    { label: tr("None (Faster)"), value: "stored" },
  ];
  // "fast" is an old value 3.x no longer offers: shown as it is.
  if (settings.compression && !compressions.some((option) => option.value === settings.compression)) {
    compressions.push({ label: settings.compression, value: settings.compression });
  }
  const size = settings.maxSourceSizeMb ?? -1;

  return (
    <Dialog
      title={editing ? tr("Edit Profile Group") : tr("Create Profile Group")}
      onClose={() => onDone(null)}
      width={500}
      className="group-dialog"
    >
      <div className="group-scroll">
        {showIcon && (
          <IconRow
            service={service}
            ask={ask}
            id={view.group}
            iconKey={view.icon}
            hasCustomIcon={view.hasCustomIcon}
            isGroup
            change={icon}
            onChange={setIcon}
          />
        )}
        <label className="group-name">
          <span className="field-label">{tr("Group Name:")}</span>
          <input
            className="text-input"
            value={name}
            placeholder={tr("Enter a name for the group...")}
            autoFocus
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <div className="group-list-title">
          <span className="field-label">{tr("Select profiles to include in this group:")}</span>
          <span className={`group-count ${state}`}>{message}</span>
        </div>
        <div className="list-box check-list group-members">
          {profiles.length === 0 && <div className="check-item group-empty">{tr("(No available profiles)")}</div>}
          {profiles.map((profile) => (
            <label key={profile.id} className="check-item">
              <input
                type="checkbox"
                checked={checked.includes(profile.id)}
                onChange={() =>
                  setChecked((now) => (now.includes(profile.id) ? now.filter((id) => id !== profile.id) : [...now, profile.id]))
                }
              />
              <span>{profile.name}</span>
            </label>
          ))}
        </div>

        {editing && (
          <fieldset className="group sub-group group-settings">
            <legend>{tr("Group Settings (Override)")}</legend>
            <div className="group-override">
            <label
              className="check-row"
              title={tr(
                "When enabled, these settings will override individual profile settings\nand global settings for all profiles in this group.",
              )}
            >
              <input
                type="checkbox"
                checked={settings.enabled}
                onChange={(event) => setSettings({ ...settings, enabled: event.target.checked })}
              />
              {tr("Enable group-level settings override")}
            </label>
            <button
              type="button"
              disabled={!settings.enabled}
              title={tr("Reset settings to global defaults")}
              onClick={() => setSettings({ ...view.defaults, enabled: settings.enabled })}
            >
              {tr("Reset to Defaults")}
            </button>
            </div>
            <fieldset className={`group-form ${settings.enabled ? "" : "dimmed"}`} disabled={!settings.enabled}>
              <span className="field-label">{tr("Max backups:")}</span>
              <SpinBox
                value={settings.maxBackups ?? 1}
                min={1}
                max={999}
                onChange={(maxBackups) => setSettings({ ...settings, maxBackups })}
              />
              <span className="field-label">{tr("Compression:")}</span>
              <select
                className="combo"
                value={settings.compression ?? "standard"}
                onChange={(event) => setSettings({ ...settings, compression: event.target.value })}
              >
                {compressions.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
              <span className="field-label">{tr("Max source size:")}</span>
              <select
                className="combo"
                value={size}
                onChange={(event) => setSettings({ ...settings, maxSourceSizeMb: Number(event.target.value) })}
              >
                {sizeOptions(size).map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </fieldset>
          </fieldset>
        )}
      </div>
      <div className="dialog-buttons">
        <button type="button" className="save-button" disabled={saving || !trimmed || taken || count === 0} onClick={() => void save()}>
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
