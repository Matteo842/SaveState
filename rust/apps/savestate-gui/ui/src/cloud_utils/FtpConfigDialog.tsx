// FtpConfigDialog.tsx — "FTP Server Configuration" (3.x
// ftp_config_dialog.py). New in 4.0: the certificate check of FTPS, which
// 3.x never did and never told.

import { useState } from "react";
import type { FtpSetup } from "../api/types";
import { tr } from "../common/i18n";
import { SpinBox } from "../gui_components/SpinBox";
import { type ConfigDialogProps, FormBox, FormCheck, PasswordInput, passwordHint, ProviderForm } from "./ProviderForm";

export function FtpConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<FtpSetup>) {
  const [form, setForm] = useState(initial);
  const change = (patch: Partial<FtpSetup>) => setForm({ ...form, ...patch });
  const sameServer =
    form.host.trim() === initial.host && form.port === initial.port && form.username.trim() === initial.username;
  return (
    <ProviderForm
      title={tr("FTP Server Configuration")}
      width={450}
      setup={{ kind: "ftp", ...form }}
      missing={() => (form.host.trim() ? null : tr("Please enter a server address."))}
      {...{ service, ask, onSaved, onClose }}
    >
      <FormBox title={tr("Server Settings")}>
        <div className="form-grid">
          <span className="field-label">{tr("Server Address:")}</span>
          <input
            className="text-input"
            autoFocus
            value={form.host}
            placeholder={tr("192.168.1.100 or myserver.com")}
            title={tr("Enter only the server address (IP or hostname).\nDo NOT include ftp:// or any protocol prefix.")}
            onChange={(event) => change({ host: event.target.value })}
          />
          <span className="field-label">{tr("Port:")}</span>
          <SpinBox value={form.port} min={1} max={65535} onChange={(port) => change({ port })} />
          <span className="field-label">{tr("Remote Path:")}</span>
          <input
            className="text-input"
            value={form.basePath}
            placeholder={tr("/ (root directory)")}
            onChange={(event) => change({ basePath: event.target.value })}
          />
        </div>
      </FormBox>
      <FormBox title={tr("Authentication")}>
        <div className="form-grid">
          <span className="field-label">{tr("Username:")}</span>
          <input
            className="text-input"
            value={form.username}
            placeholder="anonymous"
            onChange={(event) => change({ username: event.target.value })}
          />
          <span className="field-label">{tr("Password:")}</span>
          <PasswordInput
            value={form.password ?? ""}
            placeholder={passwordHint(form.passwordSaved, sameServer, tr("Leave empty for anonymous"))}
            onChange={(password) => change({ password })}
          />
        </div>
      </FormBox>
      <FormBox title={tr("Connection Options")}>
        <FormCheck
          label={tr("Use FTPS (TLS/SSL encryption)")}
          tooltip={tr("Enable secure FTP connection.\nRecommended for connections over the internet.")}
          checked={form.useTls}
          onChange={(useTls) => change({ useTls })}
        />
        <FormCheck
          label={tr("Verify SSL Certificate")}
          tooltip={tr("Verify SSL certificates.\nDisable only for self-signed certificates (not recommended).")}
          checked={form.verifySsl}
          disabled={!form.useTls}
          onChange={(verifySsl) => change({ verifySsl })}
        />
        <FormCheck
          label={tr("Passive mode (recommended)")}
          tooltip={tr("Use passive mode for FTP connections.\nThis is recommended for most setups, especially behind firewalls.")}
          checked={form.passiveMode}
          onChange={(passiveMode) => change({ passiveMode })}
        />
        <FormCheck
          label={tr("Auto-connect on startup")}
          tooltip={tr("Automatically connect to this FTP server when SaveState starts")}
          checked={form.autoConnect}
          onChange={(autoConnect) => change({ autoConnect })}
        />
      </FormBox>
    </ProviderForm>
  );
}
