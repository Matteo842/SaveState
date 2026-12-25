// GitConfigDialog.tsx — "Git Repository Configuration" (3.x
// git_config_dialog.py).

import { useState } from "react";
import type { GitSetup, ProviderSetup } from "../api/types";
import { tr } from "../common/i18n";
import { SwitchRow } from "../gui_components/SettingsPages";
import { AdvancedOptions, BrowseButton, type ConfigDialogProps, ProviderForm, TextRow } from "./ProviderForm";
import { hasRemote, hasUnusualOptions } from "./providerRules";

export function GitConfigDialog({ service, initial, ask, onSaved, onClose }: ConfigDialogProps<GitSetup>) {
  const [form, setForm] = useState(initial);
  const change = (patch: Partial<GitSetup>) => setForm({ ...form, ...patch });
  const setup: ProviderSetup = { kind: "git", ...form };
  const saved: ProviderSetup = { kind: "git", ...initial };
  const browse = async () => {
    const picked = await service
      .pickFolder(tr("Select or Create Repository Folder"), form.repoPath.trim() || null)
      .catch(() => null);
    if (picked) change({ repoPath: picked });
  };
  return (
    <ProviderForm title={tr("Git Repository Configuration")} height={520} {...{ setup, saved, service, ask, onSaved, onClose }}>
      <TextRow
        field="repoPath"
        title={tr("Repository Path:")}
        hint={tr("Local folder for the Git repo. Created if it doesn't exist.")}
        value={form.repoPath}
        placeholder={tr("C:\\path\\to\\savestate-backups.git")}
        autoFocus
        wide
        onChange={(repoPath) => change({ repoPath })}
      >
        <BrowseButton onClick={() => void browse()} />
      </TextRow>
      <TextRow
        field="remoteUrl"
        title={tr("Remote URL:")}
        hint={tr("GitHub, GitLab, Bitbucket, or any Git server. Leave empty for local-only.")}
        value={form.remoteUrl}
        placeholder="https://github.com/user/repo.git"
        wide
        onChange={(remoteUrl) => change({ remoteUrl })}
      />
      <SwitchRow title={tr("Auto-connect on startup")} checked={form.autoConnect} onChange={(autoConnect) => change({ autoConnect })} />
      <AdvancedOptions startOpen={hasUnusualOptions(saved)}>
        <TextRow field="branch" title={tr("Branch:")} value={form.branch} placeholder="main" onChange={(branch) => change({ branch })} />
        {hasRemote(form) && (
          <>
            <SwitchRow
              title={tr("Auto-push after upload")}
              hint={tr("Off: the backups stay in the folder of this computer.")}
              checked={form.autoPush}
              onChange={(autoPush) => change({ autoPush })}
            />
            <SwitchRow
              title={tr("Auto-pull before operations")}
              hint={tr("First it takes what other computers sent to the server.")}
              checked={form.autoPull}
              onChange={(autoPull) => change({ autoPull })}
            />
          </>
        )}
      </AdvancedOptions>
    </ProviderForm>
  );
}
