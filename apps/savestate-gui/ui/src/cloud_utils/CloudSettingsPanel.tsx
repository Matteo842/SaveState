// CloudSettingsPanel.tsx — "Cloud Save Settings" (3.x
// cloud_settings_panel.py), behind the gear of the title bar while the
// Cloud panel is open. After Save the background sync uses the new values
// at once (src/cloud.rs `cloud_save_sync`).

import { useEffect, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type CloudStorageView, type CloudSyncSettings } from "../api/types";
import { errorHtml } from "../common/errors";
import { fieldName, formatSize } from "../common/format";
import { tr } from "../common/i18n";
import { providerName } from "../common/notices";
import type { MessageOptions } from "../dialogs/Dialog";
import { SettingRow, SettingsPages, SwitchRow } from "../gui_components/SettingsPages";
import { SpinBox } from "../gui_components/SpinBox";
import type { Cloud } from "./useCloud";

interface Props {
  service: Service;
  cloud: Cloud;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  setStatus: (text: string) => void;
  onDone: () => void;
}

/** Nearly full: the bar says it with its color. */
const NEARLY_FULL = 90;

/** How much space is taken, with a bar when there is a limit to reach. */
function UsageRow({ title, text, percent }: { title: string; text: string; percent: number | null }) {
  return (
    <SettingRow
      title={title}
      below={
        percent !== null && (
          <span className="usage-bar" role="progressbar" aria-label={title} aria-valuenow={Math.round(percent)}>
            <span
              className={`usage-fill ${percent >= NEARLY_FULL ? "full" : ""}`}
              style={{ width: `${Math.min(100, Math.max(0, percent))}%` }}
            />
          </span>
        )
      }
    >
      <span className="usage-text">{text}</span>
    </SettingRow>
  );
}

const GB = 1024 ** 3;

export function CloudSettingsPanel({ service, cloud, ask, addLog, setStatus, onDone }: Props) {
  const [form, setForm] = useState<CloudSyncSettings | null>(cloud.setup?.sync ?? null);
  const [storage, setStorage] = useState<CloudStorageView | "loading" | "failed">("loading");
  const [saving, setSaving] = useState(false);
  const connected = cloud.connection === "on";
  useEffect(() => {
    if (!connected) return;
    let live = true;
    service.cloudStorage().then(
      (view) => live && setStorage(view),
      (error) => {
        addLog(`cloud storage: ${asErrorView(error).message}`);
        if (live) setStorage("failed");
      },
    );
    return () => {
      live = false;
    };
  }, [service, connected, addLog]);

  const settings = form ?? cloud.setup?.sync;
  if (!settings) return <div className="panel-group cloud-panel" />;
  const change = (patch: Partial<CloudSyncSettings>) => setForm({ ...settings, ...patch });

  const save = async () => {
    setSaving(true);
    try {
      await service.cloudSaveSync(settings);
    } catch (error) {
      const problem = asErrorView(error);
      addLog(`cloud settings: ${problem.message}`);
      setSaving(false);
      await ask({ title: tr("Save Error"), text: errorHtml(problem), rich: true, icon: "warning" });
      return;
    }
    await cloud.loadSetup();
    // The limits decide what is still to upload.
    void cloud.loadLocal();
    setStatus(tr("Settings saved."));
    onDone();
  };

  let whole: { text: string; percent: number | null } = { text: tr("Not connected"), percent: null };
  let mine = whole;
  if (connected && storage === "loading") {
    whole = mine = { text: tr("Loading..."), percent: null };
  } else if (connected && storage === "failed") {
    whole = mine = { text: tr("Error"), percent: null };
  } else if (connected && typeof storage === "object") {
    const { total, used, appUsage } = storage;
    whole =
      total && used !== null
        ? { text: `${formatSize(used)} / ${formatSize(total)}`, percent: (used / total) * 100 }
        : { text: tr("Unavailable"), percent: null };
    mine = settings.maxCloudStorageEnabled
      ? {
          text: `${formatSize(appUsage)} / ${settings.maxCloudStorageGb} GB`,
          percent: (appUsage / (settings.maxCloudStorageGb * GB)) * 100,
        }
      : { text: tr("{0} (no limit)", formatSize(appUsage)), percent: null };
  }
  const changed = JSON.stringify(settings) !== JSON.stringify(cloud.setup?.sync);

  return (
    <SettingsPages
      title={tr("Cloud Settings")}
      changed={changed}
      pages={[
        {
          id: "sync",
          title: tr("Sync"),
          content: (
            <>
              <SwitchRow
                title={tr("Sync on startup")}
                checked={settings.autoSyncOnStartup}
                onChange={(autoSyncOnStartup) => change({ autoSyncOnStartup })}
              />
              <SwitchRow
                title={tr("Enable periodic sync")}
                hint={tr("SaveState stays in the tray when you close the window.")}
                checked={settings.autoSyncEnabled}
                onChange={(autoSyncEnabled) => change({ autoSyncEnabled })}
              >
                <SpinBox
                  className="interval"
                  value={settings.autoSyncIntervalHours}
                  min={1}
                  max={168}
                  suffix={tr(" hrs")}
                  onChange={(autoSyncIntervalHours) => change({ autoSyncIntervalHours })}
                />
              </SwitchRow>
              <SwitchRow
                title={tr("Sync all profiles")}
                hint={tr("Off: only the profiles that already have a folder in the cloud.")}
                checked={settings.syncAllProfiles}
                onChange={(syncAllProfiles) => change({ syncAllProfiles })}
              />
              <SwitchRow
                title={tr("Show sync notifications")}
                checked={settings.showSyncNotifications}
                onChange={(showSyncNotifications) => change({ showSyncNotifications })}
              />
            </>
          ),
        },
        {
          id: "space",
          title: tr("Space"),
          content: (
            <>
              <UsageRow title={providerName(cloud.provider)} {...whole} />
              <UsageRow title={fieldName(tr("SaveState (cloud):"))} {...mine} />
              <SwitchRow
                title={tr("Limit total cloud storage")}
                hint={tr("Stop uploading when limit is reached")}
                checked={settings.maxCloudStorageEnabled}
                onChange={(maxCloudStorageEnabled) => change({ maxCloudStorageEnabled })}
              >
                <SpinBox
                  className="interval"
                  value={settings.maxCloudStorageGb}
                  min={1}
                  max={1000}
                  suffix={tr(" GB")}
                  onChange={(maxCloudStorageGb) => change({ maxCloudStorageGb })}
                />
              </SwitchRow>
              <SwitchRow
                title={tr("Limit backups per profile")}
                hint={tr("Then the oldest ones are deleted from the cloud, not from this PC. Locked backups stay.")}
                checked={settings.maxCloudBackupsEnabled}
                onChange={(maxCloudBackupsEnabled) => change({ maxCloudBackupsEnabled })}
              >
                <SpinBox
                  className="count"
                  value={settings.maxCloudBackupsCount}
                  min={1}
                  max={100}
                  suffix={tr(" backups")}
                  onChange={(maxCloudBackupsCount) => change({ maxCloudBackupsCount })}
                />
              </SwitchRow>
            </>
          ),
        },
        {
          id: "connection",
          title: tr("Connection"),
          content: (
            <>
              <SwitchRow
                title={tr("Auto-connect on startup")}
                hint={tr("Google Drive only. The other services have this option in their own settings.")}
                checked={settings.autoConnectOnStartup}
                onChange={(autoConnectOnStartup) => change({ autoConnectOnStartup })}
              />
              <SwitchRow
                title={tr("Limit bandwidth")}
                hint={tr("Limit upload/download speed")}
                checked={settings.bandwidthLimitEnabled}
                onChange={(bandwidthLimitEnabled) => change({ bandwidthLimitEnabled })}
              >
                <SpinBox
                  value={settings.bandwidthLimitMbps}
                  min={1}
                  max={1000}
                  suffix={tr(" Mbps")}
                  onChange={(bandwidthLimitMbps) => change({ bandwidthLimitMbps })}
                />
              </SwitchRow>
            </>
          ),
        },
      ]}
    >
      <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
        {tr("Save")}
      </button>
      <button type="button" className="panel-button" data-pad-key="B" onClick={onDone}>
        {tr("Cancel")}
      </button>
    </SettingsPages>
  );
}
