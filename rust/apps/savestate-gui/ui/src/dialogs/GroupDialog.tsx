// GroupDialog.tsx — the group dialogs of dialogs/group_dialog.py. For now
// GroupMemberSelectionDialog only: which members of a group to restore.
// Resolves with the chosen member ids, or null.

import { useState } from "react";
import type { ProfileRow } from "../api/types";
import { tr } from "../common/i18n";
import { Dialog } from "./Dialog";

interface Props {
  group: ProfileRow;
  onDone: (members: string[] | null) => void;
}

export function GroupMemberSelectionDialog({ group, onDone }: Props) {
  const [checked, setChecked] = useState<string[]>(group.members.map((member) => member.id));
  const toggle = (id: string) =>
    setChecked((now) => (now.includes(id) ? now.filter((other) => other !== id) : [...now, id]));
  return (
    <Dialog title={tr("Restore from Group: {0}", group.name)} onClose={() => onDone(null)} width={400} height={350}>
      <div className="dialog-label pre">
        {tr("The group '{0}' contains {1} profiles.\nSelect which profiles to restore:", group.name, group.members.length)}
      </div>
      <div className="list-box check-list">
        {group.members.map((member) => (
          <label key={member.id} className="check-item" title={member.unsupported ?? undefined}>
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
          disabled={checked.length === 0}
          onClick={() => onDone(group.members.map((member) => member.id).filter((id) => checked.includes(id)))}
        >
          OK
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
