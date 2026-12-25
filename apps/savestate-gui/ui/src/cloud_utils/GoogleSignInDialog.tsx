// GoogleSignInDialog.tsx — "Google Drive Authorization" (3.x cloud_panel.py
// `_show_auth_dialog`): the browser is open, here is its address, and a
// field for the address it ended on when it could not reach SaveState.

import { useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type GoogleAddress } from "../api/types";
import { tr } from "../common/i18n";
import { Dialog } from "../dialogs/Dialog";
import { CopyGlyph } from "../gui_components/svg_icons";
import { pasteError } from "./cloudMessages";

interface Props {
  service: Service;
  address: GoogleAddress;
  onCancel: () => void;
}

export function GoogleSignInDialog({ service, address, onCancel }: Props) {
  const [copied, setCopied] = useState(false);
  const [refused, setRefused] = useState(false);
  const [pasted, setPasted] = useState("");
  const [answer, setAnswer] = useState<{ ok: boolean; text: string } | null>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  const copy = async () => {
    setRefused(false);
    try {
      await navigator.clipboard.writeText(address.url);
    } catch {
      area.current?.select();
      if (!document.execCommand("copy")) {
        setRefused(true);
        return;
      }
    }
    setCopied(true);
  };

  const submit = async () => {
    try {
      await service.cloudGooglePaste(pasted);
      setPasted("");
      setAnswer({ ok: true, text: tr("Authorization response submitted. Finishing connection…") });
    } catch (error) {
      setAnswer({ ok: false, text: pasteError(asErrorView(error)) });
    }
  };

  return (
    <Dialog title={tr("Google Drive Authorization")} onClose={onCancel} width={540} className="cloud-dialog google-dialog">
      <div className="dialog-label pre">
        {address.opened
          ? tr(
              "A browser window should open for authorization.\n\nIf the browser didn't open automatically, copy the URL below\nand paste it into your browser to authorize SaveState.\n\nSteamOS/AppImage fallback: if authorization finishes on a page that cannot\nload, copy the complete URL from that page's address bar and paste it below.",
            )
          : tr("The browser did not open. Copy the URL below and paste it into your browser.")}
      </div>
      <textarea ref={area} className="google-url" readOnly spellCheck={false} value={address.url} />
      <div className="dialog-row google-row">
        <button type="button" disabled={!address.url} onClick={() => void copy()}>
          <CopyGlyph size={16} />
          {copied ? tr("Copied!") : tr("Copy URL")}
        </button>
        {refused && (
          <span className="copy-problem" role="alert">
            {tr("Could not copy. The text is selected: press Ctrl+C.")}
          </span>
        )}
      </div>
      <input
        className="text-input"
        value={pasted}
        spellCheck={false}
        placeholder={tr("Paste failed http://127.0.0.1:PORT/?code=...&state=... URL here")}
        onChange={(event) => setPasted(event.target.value)}
        onKeyDown={(event) => event.key === "Enter" && pasted.trim() && void submit()}
      />
      <div className="dialog-row google-row">
        <button type="button" disabled={!pasted.trim()} onClick={() => void submit()}>
          {tr("Submit Redirect URL")}
        </button>
        <span className={`cloud-test-text ${answer ? (answer.ok ? "ok" : "failed") : ""}`} role="status">
          {answer?.text}
        </span>
      </div>
      <div className="cloud-help">
        {tr("This dialog closes automatically when authorization completes. Redirect URLs contain a temporary code; do not share them.")}
      </div>
      <div className="dialog-buttons">
        <button type="button" onClick={onCancel}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
