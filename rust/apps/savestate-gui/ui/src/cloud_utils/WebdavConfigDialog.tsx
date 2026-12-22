// WebdavConfigDialog.tsx — "WebDAV Configuration" (3.x
// webdav_config_dialog.py). "Server Type" only changes the help text.

import { useState } from "react";
import type { WebDavSetup } from "../api/types";
import { tr } from "../common/i18n";
import { type ConfigDialogProps, FormBox, FormCheck, PasswordInput, passwordHint, ProviderForm } from "./ProviderForm";

type Preset = "" | "nextcloud" | "owncloud";

/** The kind of server an address belongs to. */
export function presetOf(url: string): Preset {
  if (/\/remote\.php\/dav\/files\//.test(url)) return "nextcloud";
  return /\/remote\.php\/webdav\/?$/.test(url) ? "owncloud" : "";
}

export function WebdavConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<WebDavSetup>) {
  const [form, setForm] = useState(initial);
  const [preset, setPreset] = useState<Preset>(presetOf(initial.url));
  const change = (patch: Partial<WebDavSetup>) => setForm({ ...form, ...patch });
  const sameServer = form.url.trim() === initial.url && form.username.trim() === initial.username;
  const help = {
    "": tr("Enter the full WebDAV URL including the path"),
    nextcloud: tr(
      "Nextcloud URL format: https://your-server.com/remote.php/dav/files/USERNAME/\nReplace USERNAME with your Nextcloud username",
    ),
    owncloud: tr(
      "ownCloud URL format: https://your-server.com/remote.php/webdav/\nThe username is specified in the Authentication section",
    ),
  }[preset];
  const missing = () => {
    if (!form.url.trim()) return tr("Please enter a WebDAV URL.");
    if (!form.username.trim()) return tr("Please enter a username.");
    return form.password || (form.passwordSaved && sameServer) ? null : tr("Please enter a password.");
  };
  return (
    <ProviderForm
      title={tr("WebDAV Configuration")}
      width={500}
      setup={{ kind: "webdav", ...form }}
      missing={missing}
      {...{ service, ask, onSaved, onClose }}
    >
      <FormBox title={tr("Server Settings")}>
        <div className="form-grid">
          <span className="field-label">{tr("Server Type:")}</span>
          <select className="combo" value={preset} onChange={(event) => setPreset(event.target.value as Preset)}>
            <option value="">{tr("Custom")}</option>
            <option value="nextcloud">Nextcloud</option>
            <option value="owncloud">ownCloud</option>
          </select>
          <span className="field-label">{tr("WebDAV URL:")}</span>
          <input
            className="text-input"
            autoFocus
            value={form.url}
            placeholder="https://your-server.com/remote.php/dav/files/username/"
            onChange={(event) => change({ url: event.target.value })}
          />
          <span />
          <span className="cloud-help">{help}</span>
        </div>
      </FormBox>
      <FormBox title={tr("Authentication")}>
        <div className="form-grid">
          <span className="field-label">{tr("Username:")}</span>
          <input
            className="text-input"
            value={form.username}
            placeholder={tr("Your username")}
            onChange={(event) => change({ username: event.target.value })}
          />
          <span className="field-label">{tr("Password:")}</span>
          <PasswordInput
            value={form.password ?? ""}
            placeholder={passwordHint(form.passwordSaved, sameServer, tr("Password or App Password"))}
            onChange={(password) => change({ password })}
          />
          <span />
          <span className="cloud-help">{tr("For Nextcloud/ownCloud, use an App Password from Security settings")}</span>
        </div>
      </FormBox>
      <FormBox title={tr("Advanced Options")}>
        <FormCheck
          label={tr("Verify SSL Certificate")}
          tooltip={tr("Verify SSL certificates.\nDisable only for self-signed certificates (not recommended).")}
          checked={form.verifySsl}
          onChange={(verifySsl) => change({ verifySsl })}
        />
        <FormCheck
          label={tr("Use Digest Authentication")}
          tooltip={tr("Use Digest authentication instead of Basic.\nRarely needed - most servers use Basic auth with HTTPS.")}
          checked={form.useDigest}
          onChange={(useDigest) => change({ useDigest })}
        />
        <FormCheck
          label={tr("Auto-connect on startup")}
          tooltip={tr("Automatically connect to this WebDAV server when SaveState starts")}
          checked={form.autoConnect}
          onChange={(autoConnect) => change({ autoConnect })}
        />
      </FormBox>
    </ProviderForm>
  );
}
