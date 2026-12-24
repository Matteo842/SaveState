// FtpConfigDialog.tsx — "FTP Server Configuration" (3.x
// ftp_config_dialog.py). New in 4.0: the certificate check of FTPS, which
// 3.x never did and never told.

import { useState } from "react";
import type { FtpSetup, ProviderSetup } from "../api/types";
import { tr } from "../common/i18n";
import { SwitchRow } from "../gui_components/SettingsPages";
import { SpinBox } from "../gui_components/SpinBox";
import { CertificateRow } from "./CertificateRow";
import { AdvancedOptions, type ConfigDialogProps, PasswordRow, ProviderForm, TextRow } from "./ProviderForm";
import { hasUnusualOptions, keepsPassword } from "./providerRules";

export function FtpConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<FtpSetup>) {
  const [form, setForm] = useState(initial);
  const change = (patch: Partial<FtpSetup>) => setForm({ ...form, ...patch });
  const setup: ProviderSetup = { kind: "ftp", ...form };
  const saved: ProviderSetup = { kind: "ftp", ...initial };
  return (
    <ProviderForm title={tr("FTP Server Configuration")} height={560} {...{ setup, saved, service, ask, onSaved, onClose }}>
      <TextRow
        field="host"
        title={tr("Server Address:")}
        hint={tr("Only the address, without ftp:// in front.")}
        value={form.host}
        placeholder={tr("192.168.1.100 or myserver.com")}
        autoFocus
        wide
        onChange={(host) => change({ host })}
      >
        <label className="cloud-port">
          {tr("Port:")}
          <SpinBox value={form.port} min={1} max={65535} onChange={(port) => change({ port })} />
        </label>
      </TextRow>
      <TextRow
        field="username"
        title={tr("Username:")}
        hint={tr("Leave empty for anonymous")}
        value={form.username}
        placeholder="anonymous"
        onChange={(username) => change({ username })}
      />
      <PasswordRow value={form.password} kept={keepsPassword(setup, saved)} onChange={(password) => change({ password })} />
      <TextRow
        field="basePath"
        title={tr("Remote Path:")}
        hint={tr("The folder of the server where the backups go.")}
        value={form.basePath}
        placeholder={tr("/ (root directory)")}
        onChange={(basePath) => change({ basePath })}
      />
      <SwitchRow
        title={tr("Use FTPS (TLS/SSL encryption)")}
        hint={
          form.useTls
            ? tr("Username, password and backups travel encrypted.")
            : tr("Off: username, password and backups travel without encryption. Fine at home, not over the internet.")
        }
        checked={form.useTls}
        onChange={(useTls) => change({ useTls })}
      />
      {form.useTls && <CertificateRow checked={form.verifySsl} onChange={(verifySsl) => change({ verifySsl })} />}
      <SwitchRow title={tr("Auto-connect on startup")} checked={form.autoConnect} onChange={(autoConnect) => change({ autoConnect })} />
      <AdvancedOptions startOpen={hasUnusualOptions(saved)}>
        <SwitchRow
          title={tr("Passive mode (recommended)")}
          hint={tr("It works behind routers and firewalls. Turn it off only if your server asks for it.")}
          checked={form.passiveMode}
          onChange={(passiveMode) => change({ passiveMode })}
        />
      </AdvancedOptions>
    </ProviderForm>
  );
}
