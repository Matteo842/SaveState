// SmbConfigDialog.tsx — "Network Folder Configuration" (3.x
// smb_config_dialog.py). 3.x kept the password only in memory and asked for
// it at each connection; 4.0 keeps it in the password store of the system.

import { useState } from "react";
import type { ProviderSetup, SmbSetup } from "../api/types";
import { tr } from "../common/i18n";
import { SwitchRow } from "../gui_components/SettingsPages";
import { BrowseButton, type ConfigDialogProps, PasswordRow, ProviderForm, TextRow } from "./ProviderForm";
import { keepsPassword } from "./providerRules";

export function SmbConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<SmbSetup>) {
  const [form, setForm] = useState(initial);
  const change = (patch: Partial<SmbSetup>) => setForm({ ...form, ...patch });
  const setup: ProviderSetup = { kind: "smb", ...form };
  const saved: ProviderSetup = { kind: "smb", ...initial };
  const browse = async () => {
    const picked = await service.pickFolder(tr("Select Network Folder"), form.path.trim() || null).catch(() => null);
    if (picked) change({ path: picked });
  };
  return (
    <ProviderForm title={tr("Network Folder Configuration")} height={470} {...{ setup, saved, service, ask, onSaved, onClose }}>
      <TextRow
        field="path"
        title={tr("Network Path")}
        hint={tr("A shared folder, a network drive or a folder of this computer. smb:// addresses work too.")}
        value={form.path}
        placeholder={"\\\\server\\share\\folder"}
        autoFocus
        wide
        onChange={(path) => change({ path })}
      >
        <BrowseButton onClick={() => void browse()} />
      </TextRow>
      <SwitchRow
        title={tr("Use different credentials")}
        hint={tr("Only if the folder asks for a username and a password.")}
        checked={form.useCredentials}
        onChange={(useCredentials) => change({ useCredentials })}
      />
      {form.useCredentials && (
        <>
          <TextRow
            field="username"
            title={tr("Username:")}
            value={form.username}
            hint={tr("domain\\username or username@domain")}
            onChange={(username) => change({ username })}
          />
          <PasswordRow value={form.password} kept={keepsPassword(setup, saved)} onChange={(password) => change({ password })} />
        </>
      )}
      <SwitchRow title={tr("Auto-connect on startup")} checked={form.autoConnect} onChange={(autoConnect) => change({ autoConnect })} />
    </ProviderForm>
  );
}
