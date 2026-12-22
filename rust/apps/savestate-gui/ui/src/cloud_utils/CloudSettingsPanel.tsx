// CloudSettingsPanel.tsx — "Cloud Save Settings" (3.x
// cloud_settings_panel.py), behind the gear of the title bar while the
// Cloud panel is open. After Save the background sync uses the new values
// at once (src/cloud.rs `cloud_save_sync`).

import { useEffect, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type CloudStorageView, type CloudSyncSettings } from "../api/types";
import { errorHtml } from "../common/errors";
import { formatSize } from "../common/format";
import { tr } from "../common/i18n";
import { providerName } from "../common/notices";
import type { MessageOptions } from "../dialogs/Dialog";
import { SpinBox } from "../gui_components/SpinBox";
import { FormBox, FormCheck } from "./ProviderForm";
import type { Cloud } from "./useCloud";

interface Props {
  service: Service;
  cloud: Cloud;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  setStatus: (text: string) => void;
  onDone: () => void;
}

/** A QProgressBar with its text in the middle. */
function UsageBar({ text, percent }: { text: string; percent: number }) {
  return (
    <span className="usage-bar" role="progressbar" aria-valuenow={Math.round(percent)}>
      <span className="usage-fill" style={{ width: `${Math.min(100, Math.max(0, percent))}%` }} />
      <span className="usage-text">{text}</span>
    </span>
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
    setStatus(tr("Settings saved."));
    onDone();
  };

  let whole = { text: tr("Not connected"), percent: 0 };
  let mine: { text: string; percent: number } | string = whole;
  if (connected && storage === "loading") {
    whole = mine = { text: tr("Loading..."), percent: 0 };
  } else if (connected && storage === "failed") {
    whole = mine = { text: tr("Error"), percent: 0 };
  } else if (connected && typeof storage === "object") {
    const { total, used, appUsage } = storage;
    whole =
      total && used !== null
        ? { text: `${formatSize(used)} / ${formatSize(total)}`, percent: (used / total) * 100 }
        : { text: tr("Unavailable"), percent: 0 };
    mine = settings.maxCloudStorageEnabled
      ? {
          text: `${formatSize(appUsage)} / ${settings.maxCloudStorageGb} GB`,
          percent: (appUsage / (settings.maxCloudStorageGb * GB)) * 100,
        }
      : tr("{0} (no limit)", formatSize(appUsage));
  }

  return (
    <div className="panel-group cloud-panel cloud-settings">
      <div className="cloud-top">
        <h2>{tr("<h2>Cloud Save Settings</h2>").replace(/<\/?h2>/g, "")}</h2>
      </div>
      <div className="cloud-description">{tr("Configure sync behavior, backup management, and notifications.")}</div>
      <div className="cloud-columns">
        <div className="cloud-column">
          <FormBox title={tr("Connection")}>
            <FormCheck
              label={tr("Auto-connect on startup")}
              tooltip={tr("Automatically connect to Google Drive when SaveState starts")}
              checked={settings.autoConnectOnStartup}
              onChange={(autoConnectOnStartup) => change({ autoConnectOnStartup })}
            />
          </FormBox>
          <FormBox title={tr("Automatic Sync")}>
            <FormCheck
              label={tr("Sync on startup")}
              tooltip={tr("Sync all profiles when SaveState starts")}
              checked={settings.autoSyncOnStartup}
              onChange={(autoSyncOnStartup) => change({ autoSyncOnStartup })}
            />
            <FormCheck
              label={tr("Enable periodic sync")}
              tooltip={tr("Run background sync at regular intervals")}
              checked={settings.autoSyncEnabled}
              onChange={(autoSyncEnabled) => change({ autoSyncEnabled })}
            />
            <div className="cloud-spin-row">
              <span className="field-label">{tr("Interval:")}</span>
              <SpinBox
                className="interval"
                value={settings.autoSyncIntervalHours}
                min={1}
                max={168}
                suffix={tr(" hrs")}
                disabled={!settings.autoSyncEnabled}
                onChange={(autoSyncIntervalHours) => change({ autoSyncIntervalHours })}
              />
            </div>
          </FormBox>
          <FormBox title={tr("Profile Sync")}>
            <FormCheck
              label={tr("Sync all profiles")}
              tooltip={`${tr("Sync all profiles automatically")}\n${tr("Unticked: only the profiles that already have a folder in the cloud.")}`}
              checked={settings.syncAllProfiles}
              onChange={(syncAllProfiles) => change({ syncAllProfiles })}
            />
          </FormBox>
          <FormBox title={tr("Backup Management")}>
            <FormCheck
              label={tr("Limit backups per profile")}
              tooltip={tr("Delete oldest backups when limit reached")}
              checked={settings.maxCloudBackupsEnabled}
              onChange={(maxCloudBackupsEnabled) => change({ maxCloudBackupsEnabled })}
            />
            <div className={`cloud-spin-row indented ${settings.maxCloudBackupsEnabled ? "" : "dimmed"}`}>
              <span className="field-label">{tr("Keep:")}</span>
              <SpinBox
                className="count"
                value={settings.maxCloudBackupsCount}
                min={1}
                max={100}
                suffix={tr(" backups")}
                disabled={!settings.maxCloudBackupsEnabled}
                onChange={(maxCloudBackupsCount) => change({ maxCloudBackupsCount })}
              />
            </div>
          </FormBox>
        </div>
        <div className="cloud-column">
          <FormBox title={tr("Storage Status")}>
            <div className="usage-row">
              <span className="field-label">{providerName(cloud.provider)}:</span>
              <UsageBar {...whole} />
            </div>
            <div className="usage-row">
              <span className="field-label">{tr("SaveState (cloud):")}</span>
              {typeof mine === "string" ? <span>{mine}</span> : <UsageBar {...mine} />}
            </div>
          </FormBox>
          <FormBox title={tr("Advanced")}>
            <div className="cloud-spin-row">
              <FormCheck
                label={tr("Limit bandwidth")}
                tooltip={tr("Limit upload/download speed")}
                checked={settings.bandwidthLimitEnabled}
                onChange={(bandwidthLimitEnabled) => change({ bandwidthLimitEnabled })}
              />
              <SpinBox
                value={settings.bandwidthLimitMbps}
                min={1}
                max={1000}
                suffix={tr(" Mbps")}
                disabled={!settings.bandwidthLimitEnabled}
                onChange={(bandwidthLimitMbps) => change({ bandwidthLimitMbps })}
              />
            </div>
          </FormBox>
          <FormBox title={tr("Storage Limit")}>
            <FormCheck
              label={tr("Limit total cloud storage")}
              tooltip={tr("Stop uploading when limit is reached")}
              checked={settings.maxCloudStorageEnabled}
              onChange={(maxCloudStorageEnabled) => change({ maxCloudStorageEnabled })}
            />
            <div className={`cloud-spin-row indented ${settings.maxCloudStorageEnabled ? "" : "dimmed"}`}>
              <span className="field-label">{tr("Max:")}</span>
              <SpinBox
                value={settings.maxCloudStorageGb}
                min={1}
                max={1000}
                suffix={tr(" GB")}
                disabled={!settings.maxCloudStorageEnabled}
                onChange={(maxCloudStorageGb) => change({ maxCloudStorageGb })}
              />
            </div>
          </FormBox>
          <FormBox title={tr("Notifications")}>
            <FormCheck
              label={tr("Show sync notifications")}
              tooltip={tr("Show notifications when sync completes")}
              checked={settings.showSyncNotifications}
              onChange={(showSyncNotifications) => change({ showSyncNotifications })}
            />
          </FormBox>
        </div>
      </div>
      <div className="panel-buttons">
        <button type="button" className="panel-button" data-pad-key="B" onClick={onDone}>
          {tr("Cancel")}
        </button>
        <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
          {tr("Save")}
        </button>
      </div>
    </div>
  );
}
