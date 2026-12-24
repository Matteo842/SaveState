// WebdavConfigDialog.tsx — "WebDAV Configuration" (3.x
// webdav_config_dialog.py). "Server Type" only changes the help.

import { useState } from "react";
import type { ProviderSetup, WebDavSetup } from "../api/types";
import { fieldName } from "../common/format";
import { tr } from "../common/i18n";
import { SettingRow, SwitchRow } from "../gui_components/SettingsPages";
import { CertificateRow } from "./CertificateRow";
import { AdvancedOptions, type ConfigDialogProps, PasswordRow, ProviderForm, TextRow } from "./ProviderForm";
import { hasUnusualOptions, isPlainHttp, keepsPassword, type ServerType, serverTypeOf } from "./providerRules";

export function WebdavConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<WebDavSetup>) {
  const [form, setForm] = useState(initial);
  const [type, setType] = useState<ServerType>(serverTypeOf(initial.url));
  const change = (patch: Partial<WebDavSetup>) => setForm({ ...form, ...patch });
  const setup: ProviderSetup = { kind: "webdav", ...form };
  const saved: ProviderSetup = { kind: "webdav", ...initial };
  const plain = isPlainHttp(form.url);
  const help = {
    "": tr("Enter the full WebDAV URL including the path"),
    nextcloud: tr(
      "Like this, with your username in place of USERNAME:\n{0}",
      "https://your-server.com/remote.php/dav/files/USERNAME/",
    ),
    owncloud: tr("Like this:\n{0}", "https://your-server.com/remote.php/webdav/"),
  }[type];
  return (
    <ProviderForm title={tr("WebDAV Configuration")} height={560} {...{ setup, saved, service, ask, onSaved, onClose }}>
      <SettingRow title={fieldName(tr("Server Type:"))}>
        <select
          className="combo set-combo"
          aria-label={fieldName(tr("Server Type:"))}
          value={type}
          onChange={(event) => setType(event.target.value as ServerType)}
        >
          <option value="">{tr("Custom")}</option>
          <option value="nextcloud">Nextcloud</option>
          <option value="owncloud">ownCloud</option>
        </select>
      </SettingRow>
      <TextRow
        field="url"
        title={tr("WebDAV URL:")}
        hint={plain ? tr("http:// is without encryption: username, password and backups can be read on the way. Fine at home, not over the internet.") : help}
        tone={plain ? "warning" : undefined}
        value={form.url}
        placeholder="https://server.com/remote.php/dav/files/username/"
        autoFocus
        wide
        onChange={(url) => change({ url })}
      />
      <TextRow field="username" title={tr("Username:")} value={form.username} onChange={(username) => change({ username })} />
      <PasswordRow
        value={form.password}
        kept={keepsPassword(setup, saved)}
        hint={type ? tr("For Nextcloud/ownCloud, use an App Password from Security settings") : undefined}
        onChange={(password) => change({ password })}
      />
      {!plain && <CertificateRow checked={form.verifySsl} onChange={(verifySsl) => change({ verifySsl })} />}
      <SwitchRow title={tr("Auto-connect on startup")} checked={form.autoConnect} onChange={(autoConnect) => change({ autoConnect })} />
      <AdvancedOptions startOpen={hasUnusualOptions(saved)}>
        <SwitchRow
          title={tr("Use Digest Authentication")}
          hint={tr("Another way to send the password. Turn it on only if your server asks for it.")}
          checked={form.useDigest}
          onChange={(useDigest) => change({ useDigest })}
        />
      </AdvancedOptions>
    </ProviderForm>
  );
}
