// SmbConfigDialog.tsx — "Network Folder Configuration" (3.x
// smb_config_dialog.py). 3.x kept the password only in memory and asked for
// it at each connection; 4.0 keeps it in the password store of the system.

import { useState } from "react";
import type { SmbSetup } from "../api/types";
import { tr } from "../common/i18n";
import { Icon } from "../gui_components/svg_icons";
import { type ConfigDialogProps, FormBox, FormCheck, PasswordInput, passwordHint, ProviderForm } from "./ProviderForm";

export function SmbConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<SmbSetup>) {
  const [form, setForm] = useState(initial);
  const change = (patch: Partial<SmbSetup>) => setForm({ ...form, ...patch });
  const sameServer = form.path.trim() === initial.path && form.username.trim() === initial.username;
  const browse = async () => {
    const picked = await service.pickFolder(tr("Select Network Folder"), form.path.trim() || null).catch(() => null);
    if (picked) change({ path: picked });
  };
  const missing = () => {
    if (!form.path.trim()) return tr("Please enter a network path.");
    if (!form.useCredentials) return null;
    if (!form.username.trim()) return tr("Please enter a username.");
    return form.password || (form.passwordSaved && sameServer) ? null : tr("Please enter a password.");
  };
  return (
    <ProviderForm
      title={tr("Network Folder Configuration")}
      width={500}
      setup={{ kind: "smb", ...form }}
      missing={missing}
      {...{ service, ask, onSaved, onClose }}
    >
      <div className="cloud-heading">{tr("Configure Network Folder")}</div>
      <div className="cloud-intro">
        {tr(
          "Sync your save backups to a network share or local folder.\nSupports smb:// URIs, Windows shares (\\\\server\\share), mapped drives, and local folders.",
        )}
      </div>
      <FormBox title={tr("Network Path")}>
        <div className="form-grid">
          <span className="field-label">{tr("Path:")}</span>
          <span className="cloud-path">
            <input
              className="text-input"
              autoFocus
              value={form.path}
              placeholder={tr("smb://server/share/folder, \\\\server\\share\\folder, or /mnt/nas/folder")}
              onChange={(event) => change({ path: event.target.value })}
            />
            <button type="button" onClick={() => void browse()}>
              <Icon name="openFolder" size={16} />
              {tr("Browse...")}
            </button>
          </span>
        </div>
      </FormBox>
      <FormBox title={tr("Authentication (Optional)")}>
        <FormCheck
          label={tr("Use different credentials")}
          checked={form.useCredentials}
          onChange={(useCredentials) => change({ useCredentials })}
        />
        {form.useCredentials && (
          <div className="form-grid">
            <span className="field-label">{tr("Username:")}</span>
            <input
              className="text-input"
              value={form.username}
              placeholder={tr("domain\\username or username@domain")}
              onChange={(event) => change({ username: event.target.value })}
            />
            <span className="field-label">{tr("Password:")}</span>
            <PasswordInput
              value={form.password ?? ""}
              placeholder={passwordHint(form.passwordSaved, sameServer, "")}
              onChange={(password) => change({ password })}
            />
            <span className="cloud-help form-span">
              {tr("The password is kept in the password store of the system (Windows Credential Manager, GNOME Keyring, KWallet), never in a file.")}
            </span>
          </div>
        )}
      </FormBox>
      <FormCheck
        label={tr("Auto-connect on startup")}
        tooltip={tr("Automatically connect to this network folder when SaveState starts")}
        checked={form.autoConnect}
        onChange={(autoConnect) => change({ autoConnect })}
      />
    </ProviderForm>
  );
}
