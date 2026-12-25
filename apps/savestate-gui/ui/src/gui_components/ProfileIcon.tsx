// ProfileIcon.tsx — the icon of a profile or group, and the "Icon:" row of
// the profile editor and the group dialog (3.x icon_extractor.py and
// `_update_edit_icon_preview`). The picture comes from the service by its
// address and appears when it is ready; the list never waits for it.

import { useState, type ReactNode } from "react";
import type { Service } from "../api/service";
import { asErrorView, type IconChange } from "../api/types";
import { tr } from "../common/i18n";
import type { MessageOptions } from "../dialogs/Dialog";
import { FileGlyph, FolderGlyph } from "./svg_icons";

/** A picture, or `fallback` when it cannot be read. */
function Picture({ src, size, fallback }: { src: string; size: number; fallback: ReactNode }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (failed === src) return fallback;
  return (
    <img className="game-icon" src={src} width={size} height={size} alt="" draggable={false} onError={() => setFailed(src)} />
  );
}

interface RowIconProps {
  service: Service;
  row: { id: string; icon: string | null; isGroup: boolean };
  size: number;
  /** The "Show game icons in profile list" setting. */
  show: boolean;
}

/** The icon in the profile table. A group always has one (a folder, as 3.x). */
export function RowIcon({ service, row, size, show }: RowIconProps) {
  const fallback = row.isGroup ? (
    <span className="profile-icon">
      <FolderGlyph size={size} />
    </span>
  ) : null;
  if (!show || !row.icon) return fallback;
  return (
    <span className="profile-icon">
      <Picture src={service.iconUrl(row.id, row.icon, size)} size={size} fallback={row.isGroup ? <FolderGlyph size={size} /> : null} />
    </span>
  );
}

/** The kinds of files of the picker, from the one 3.x filter text
 *  ("Icon sources (...);;Images (...);;..."): the names before the "(". */
export function iconFilterNames() {
  const names = tr(
    "Icon sources (*.png *.jpg *.jpeg *.bmp *.webp *.ico *.svg {0});;Images (*.png *.jpg *.jpeg *.bmp *.webp *.ico *.svg);;Programs / shortcuts ({0});;All files (*)",
    "",
  )
    .split(";;")
    .map((part) => part.replace(/\s*[(（].*$/, "").trim());
  const [sources = "", images = "", programs = "", all = ""] = names;
  return { sources, images, programs, all };
}

interface IconRowProps {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** The profile or group shown; null for a new group. */
  id: string | null;
  /** `icon` of its row. */
  iconKey: string | null;
  hasCustomIcon: boolean;
  isGroup: boolean;
  change: IconChange | null;
  onChange: (change: IconChange | null) => void;
}

/** "Icon: [picture] Change Icon... Reset". Nothing is saved here: the
 *  choice goes with the Save button of the panel. */
export function IconRow({ service, ask, id, iconKey, hasCustomIcon, isGroup, change, onChange }: IconRowProps) {
  const [preview, setPreview] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const empty = isGroup ? <FolderGlyph size={40} /> : <FileGlyph size={40} />;

  const pick = async () => {
    setPicking(true);
    try {
      const path = await service.pickIcon(isGroup ? tr("Select Group Icon") : tr("Select Profile Icon"), iconFilterNames());
      if (!path) return;
      setPreview(await service.iconPreview(path, 48 * Math.ceil(devicePixelRatio)));
      onChange({ kind: "set", path });
    } catch (error) {
      console.warn("icon", asErrorView(error).message);
      await ask({
        title: tr("Icon Error"),
        text: tr("<b>This file is not a picture that SaveState can use.</b> Choose a PNG, JPG, BMP, ICO, WEBP or SVG file."),
        rich: true,
        icon: "warning",
      });
    } finally {
      setPicking(false);
    }
  };

  let src: string | null = null;
  if (change?.kind === "set") src = preview;
  else if (change?.kind === "reset") src = isGroup || !id ? null : service.iconUrl(id, "auto", 48, true);
  else if (id && iconKey) src = service.iconUrl(id, iconKey, 48);
  const custom = change ? change.kind === "set" : hasCustomIcon;

  return (
    <div className="editor-row icon-row">
      <span className="field-label">{tr("Icon:")}</span>
      <div className="icon-preview">{src ? <Picture src={src} size={48} fallback={empty} /> : empty}</div>
      <button
        type="button"
        className="panel-button icon-button"
        disabled={picking}
        title={tr(
          "Pick a custom image (PNG, JPG, ICO, BMP, WEBP, SVG) or steal the icon from a program / shortcut (.exe, .dll, .lnk, .desktop, .AppImage)",
        )}
        onClick={() => void pick()}
      >
        {tr("Change Icon...")}
      </button>
      <button
        type="button"
        className="panel-button icon-button"
        disabled={!custom}
        title={
          isGroup
            ? tr("Remove the custom icon and use the default folder icon")
            : tr("Remove the custom icon and use the automatically detected one")
        }
        onClick={() => onChange(hasCustomIcon ? { kind: "reset" } : null)}
      >
        {tr("Reset")}
      </button>
    </div>
  );
}
