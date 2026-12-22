// GitConfigDialog.tsx — "Git Repository Configuration" (3.x
// git_config_dialog.py).

import { useState } from "react";
import type { GitSetup } from "../api/types";
import { tr } from "../common/i18n";
import { Icon } from "../gui_components/svg_icons";
import { type ConfigDialogProps, FormBox, FormCheck, ProviderForm } from "./ProviderForm";

export function GitConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<GitSetup>) {
  const [form, setForm] = useState(initial);
  const change = (patch: Partial<GitSetup>) => setForm({ ...form, ...patch });
  const browse = async () => {
    const picked = await service
      .pickFolder(tr("Select or Create Repository Folder"), form.repoPath.trim() || null)
      .catch(() => null);
    if (picked) change({ repoPath: picked });
  };
  return (
    <ProviderForm
      title={tr("Git Repository Configuration")}
      width={500}
      setup={{ kind: "git", ...form }}
      missing={() => (form.repoPath.trim() ? null : tr("Please enter a repository path."))}
      {...{ service, ask, onSaved, onClose }}
    >
      <FormBox title={tr("Repository")}>
        <div className="form-grid">
          <span className="field-label">{tr("Repository Path:")}</span>
          <span className="cloud-path">
            <input
              className="text-input"
              autoFocus
              value={form.repoPath}
              placeholder={tr("C:\\path\\to\\savestate-backups.git")}
              onChange={(event) => change({ repoPath: event.target.value })}
            />
            <button type="button" onClick={() => void browse()}>
              <Icon name="openFolder" size={16} />
              {tr("Browse...")}
            </button>
          </span>
          <span />
          <span className="cloud-help">{tr("Local folder for the Git repo. Created if it doesn't exist.")}</span>
          <span className="field-label">{tr("Branch:")}</span>
          <input
            className="text-input"
            value={form.branch}
            placeholder="main"
            onChange={(event) => change({ branch: event.target.value })}
          />
        </div>
      </FormBox>
      <FormBox title={tr("Remote (Optional)")}>
        <div className="form-grid">
          <span className="field-label">{tr("Remote URL:")}</span>
          <input
            className="text-input"
            value={form.remoteUrl}
            placeholder={tr("https://github.com/user/repo.git or git@github.com:user/repo.git")}
            onChange={(event) => change({ remoteUrl: event.target.value })}
          />
          <span />
          <span className="cloud-help">
            {tr("GitHub, GitLab, Bitbucket, or any Git server. Leave empty for local-only.")}
          </span>
        </div>
      </FormBox>
      <FormBox title={tr("Sync Options")}>
        <FormCheck
          label={tr("Auto-push after upload")}
          tooltip={tr("Push to remote after each upload")}
          checked={form.autoPush}
          onChange={(autoPush) => change({ autoPush })}
        />
        <FormCheck
          label={tr("Auto-pull before operations")}
          tooltip={tr("Pull from remote before upload/download")}
          checked={form.autoPull}
          onChange={(autoPull) => change({ autoPull })}
        />
        <FormCheck
          label={tr("Auto-connect on startup")}
          tooltip={tr("Connect to this repo when SaveState starts")}
          checked={form.autoConnect}
          onChange={(autoConnect) => change({ autoConnect })}
        />
      </FormBox>
    </ProviderForm>
  );
}
