// CertificateRow.tsx — the certificate check of FTPS and WebDAV, in plain
// words: what it is for, and what is lost without it.

import { tr } from "../common/i18n";
import { SwitchRow } from "../gui_components/SettingsPages";

export function CertificateRow({ checked, onChange }: { checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <SwitchRow
      title={tr("Verify SSL Certificate")}
      hint={
        checked
          ? tr("It checks that the server is really yours.")
          : tr("Off: SaveState cannot tell if the server is really yours. Only for your own server with a certificate made by you.")
      }
      tone={checked ? undefined : "warning"}
      checked={checked}
      onChange={onChange}
    />
  );
}
