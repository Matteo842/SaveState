// RommConfigDialog.tsx — "RomM Configuration": the address of the server and
// a client API token, which goes where the passwords of the others go.

import { useState } from "react";
import type { ProviderSetup, RommSetup } from "../api/types";
import { tr } from "../common/i18n";
import { SwitchRow } from "../gui_components/SettingsPages";
import { CertificateRow } from "./CertificateRow";
import { type ConfigDialogProps, ProviderForm, TextRow } from "./ProviderForm";
import { isPlainHttp, keepsPassword } from "./providerRules";

export function RommConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<RommSetup>) {
  const [form, setForm] = useState(initial);
  const change = (patch: Partial<RommSetup>) => setForm({ ...form, ...patch });
  const setup: ProviderSetup = { kind: "romm", ...form };
  const saved: ProviderSetup = { kind: "romm", ...initial };
  const plain = isPlainHttp(form.url);
  const kept = keepsPassword(setup, saved);
  return (
    <ProviderForm title={tr("RomM Configuration")} height={480} {...{ setup, saved, service, ask, onSaved, onClose }}>
      <TextRow
        field="url"
        title={tr("RomM address:")}
        hint={
          plain
            ? tr("http:// is without encryption: the token and the backups can be read on the way. Fine at home, not over the internet.")
            : tr("The address you open RomM with in the browser")
        }
        tone={plain ? "warning" : undefined}
        value={form.url}
        placeholder="https://romm.example.com"
        autoFocus
        wide
        onChange={(url) => change({ url })}
      />
      <TextRow
        field="password"
        title={tr("Token:")}
        hint={
          kept
            ? tr("The saved token will be used if left blank")
            : tr("Create it in RomM under \"Client API Tokens\", with the permissions {0} and {1}.", "assets.read, assets.write", "roms.read")
        }
        value={form.password ?? ""}
        placeholder={kept ? tr("Token saved") : "rmm_..."}
        password
        wide
        onChange={(password) => change({ password })}
      />
      {!plain && <CertificateRow checked={form.verifySsl} onChange={(verifySsl) => change({ verifySsl })} />}
      <SwitchRow title={tr("Auto-connect on startup")} checked={form.autoConnect} onChange={(autoConnect) => change({ autoConnect })} />
    </ProviderForm>
  );
}
