// CloudProfileLinkDialog.tsx — "Set Up Downloaded Backup" (3.x
// cloud_panel.py `CloudProfileLinkDialog`): which profile a downloaded
// backup folder belongs to, and where this computer keeps the saves.
// Nothing is restored here.

import { useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type CloudLinkInfo } from "../api/types";
import { tr } from "../common/i18n";
import { Dialog, type MessageOptions } from "../dialogs/Dialog";
import { FileGlyph, Icon } from "../gui_components/svg_icons";
import { linkError } from "./cloudMessages";

interface Props {
  service: Service;
  info: CloudLinkInfo;
  ask: (options: MessageOptions) => Promise<string | null>;
  onDone: (linked: boolean) => void;
}

export function CloudProfileLinkDialog({ service, info, ask, onDone }: Props) {
  const pathsOf = (id: string | null) => {
    const known = info.candidates.find((candidate) => candidate.id === id)?.paths ?? [];
    return info.paths.map((_, index) => known[index] ?? "");
  };
  const [profile, setProfile] = useState<string | null>(info.preferred);
  const [name, setName] = useState(info.suggestedName);
  const [paths, setPaths] = useState(() => pathsOf(info.preferred));
  const [saving, setSaving] = useState(false);
  const chosen = info.candidates.find((candidate) => candidate.id === profile);

  const setPath = (index: number, path: string) => setPaths((now) => now.map((old, at) => (at === index ? path : old)));
  const browse = async (index: number, kind: "file" | "folder") => {
    const title = tr("Choose the game's local save file or folder");
    const picked = await (
      kind === "file" ? service.pickFile(title) : service.pickFolder(title, paths[index].trim() || null)
    ).catch(() => null);
    if (picked) setPath(index, picked);
  };

  const refuse = (text: string) => ask({ title: tr("Cannot Link Backup"), text, rich: true, icon: "warning" });
  const accept = async () => {
    if (chosen && !chosen.emulator && chosen.paths.length > info.paths.length) {
      await refuse(
        tr("<b>This profile has more save paths than the downloaded backup.</b> Choose another profile or edit this one first."),
      );
      return;
    }
    setSaving(true);
    try {
      await service.cloudLink({
        folder: info.folder,
        profile,
        newName: name,
        savePaths: chosen?.emulator ? null : paths,
      });
      onDone(true);
    } catch (error) {
      setSaving(false);
      await refuse(linkError(asErrorView(error)));
    }
  };

  return (
    <Dialog title={tr("Set Up Downloaded Backup")} onClose={() => onDone(false)} width={540} className="cloud-dialog">
      <div className="dialog-label">
        {tr(
          "Backups for '{0}'{1} are on this device. Choose where this device keeps the game's saves. No backup will be restored now.",
          info.folder,
          info.platform ? tr(" (created on {0})", info.platform) : "",
        )}
      </div>
      <select
        className="combo"
        value={profile ?? ""}
        onChange={(event) => {
          const id = event.target.value || null;
          setProfile(id);
          setPaths(pathsOf(id));
        }}
      >
        <option value="">{tr("Create a new profile")}</option>
        {info.candidates.map((candidate) => (
          <option key={candidate.id} value={candidate.id}>
            {tr("Use existing profile: {0}", candidate.name)}
          </option>
        ))}
      </select>
      {profile === null && (
        <label className="link-field">
          <span className="dialog-label">{tr("Profile name")}</span>
          <input className="text-input" value={name} onChange={(event) => setName(event.target.value)} />
        </label>
      )}
      {/* An emulator profile finds its saves by itself. */}
      {!chosen?.emulator && (
        <div className="link-paths">
          {info.paths.map((original, index) => (
            <div key={`${index}-${original}`} className="link-field">
              <span className="dialog-label">
                {info.paths.length > 1
                  ? tr("Save Path {0} on this device (original: {1})", index + 1, original)
                  : tr("Save Path on this device (file or folder)")}
              </span>
              <span className="cloud-path">
                <input
                  className="text-input"
                  value={paths[index]}
                  placeholder={tr("Choose the file or folder")}
                  onChange={(event) => setPath(index, event.target.value)}
                />
                <button type="button" onClick={() => void browse(index, "folder")}>
                  <Icon name="openFolder" size={16} />
                  {tr("Folder...")}
                </button>
                <button type="button" onClick={() => void browse(index, "file")}>
                  <FileGlyph size={16} />
                  {tr("File...")}
                </button>
              </span>
            </div>
          ))}
        </div>
      )}
      <div className="dialog-buttons">
        <button type="button" className="save-button" disabled={saving} onClick={() => void accept()}>
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(false)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
