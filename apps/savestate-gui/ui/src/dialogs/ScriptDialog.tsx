// ScriptDialog.tsx — "Playnite Script" and "Heroic Script" (3.x
// gui_handlers.py `handle_playnite_script`, `handle_heroic_script`): what
// to do in the launcher, the line or the file to use, and a button that
// copies it.

import { useEffect, useRef, useState } from "react";
import { tr } from "../common/i18n";
import { CopyGlyph, Icon } from "../gui_components/svg_icons";
import { Dialog } from "./Dialog";

/** The texts of 3.x start with an emoji: here our own icons take its place. */
const withoutEmoji = (text: string) => text.replace(/^(?:ℹ|[^\p{L}])+/u, "");

interface Props {
  kind: "playnite" | "heroic";
  profile: string;
  /** Playnite: the script line. Heroic: the path of the script file. */
  text: string;
  onOpenFolder: () => void;
  onClose: () => void;
}

export function ScriptDialog({ kind, profile, text, onOpenFolder, onClose }: Props) {
  const [copied, setCopied] = useState(false);
  const [refused, setRefused] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  const copy = async () => {
    setRefused(false);
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // No clipboard access for the page: the old way, from the selection.
      area.current?.select();
      if (!document.execCommand("copy")) {
        setRefused(true);
        return;
      }
    }
    setCopied(true);
  };

  const playnite = kind === "playnite";
  const steps = playnite
    ? [
        tr("In Playnite, right-click the game and select <b>Edit...</b>"),
        tr("Go to the <b>Scripts</b> tab"),
        tr('Paste the script below into <b>"Script to execute after game exits"</b>'),
        tr('Uncheck <b>"Execute global script"</b> if you only want this specific action'),
        tr("Click <b>Save</b>"),
      ]
    : [
        tr("In Heroic, click the <b>settings icon</b> on the game"),
        tr("Go to the <b>Advanced</b> tab"),
        tr('In <b>"Select a script to run when game exits"</b>, click the <b>folder icon</b>'),
        tr("Navigate to the script path shown below and <b>select the file</b>"),
        tr("The setting is saved automatically"),
      ];

  return (
    <Dialog
      title={playnite ? tr("Playnite Integration — {0}", profile) : tr("Heroic Integration — {0}", profile)}
      onClose={onClose}
      width={600}
      className={`script-dialog ${kind}`}
    >
      <div className="script-title">
        <Icon name={kind} size={24} />
        {withoutEmoji(playnite ? tr("🎮  Playnite — Auto Backup") : tr("🎮  Heroic Games Launcher — Auto Backup"))}
      </div>
      <div className="script-profile">{tr("Profile: {0}", profile)}</div>
      <hr />
      {!playnite && (
        <div className="script-done">
          <Icon name="notifySuccess" size={16} />
          {withoutEmoji(tr("✅  Script file created successfully!"))}
        </div>
      )}
      <div className="script-heading">{withoutEmoji(tr("📋  How to use:"))}</div>
      <ol className="script-steps">
        {steps.map((step) => (
          // <b> of our own translations, no user text.
          <li key={step}>
            <span dangerouslySetInnerHTML={{ __html: step }} />
          </li>
        ))}
      </ol>
      <hr />
      <div className="script-heading">{playnite ? tr("PowerShell Script:") : tr("Script file path:")}</div>
      <textarea ref={area} className="script-text" readOnly value={text} spellCheck={false} />
      {refused && (
        <div className="copy-problem" role="alert">
          {tr("Could not copy. The text is selected: press Ctrl+C.")}
        </div>
      )}
      <div className="script-note">
        {withoutEmoji(tr("ℹ️  The backup will run silently when you close the game. A notification popup will confirm the result."))}
      </div>
      <div className="dialog-buttons">
        {!playnite && (
          <button type="button" onClick={onOpenFolder}>
            <Icon name="openFolder" size={16} />
            {withoutEmoji(tr("📂  Open Folder"))}
          </button>
        )}
        <button type="button" className="save-button" onClick={() => void copy()}>
          <CopyGlyph size={16} />
          {copied ? tr("Copied!") : withoutEmoji(playnite ? tr("📋  Copy to Clipboard") : tr("📋  Copy Path"))}
        </button>
        <button type="button" onClick={onClose}>
          {tr("Close")}
        </button>
      </div>
    </Dialog>
  );
}
