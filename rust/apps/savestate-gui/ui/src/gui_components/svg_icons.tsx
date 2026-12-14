// svg_icons.tsx — the icons of 3.x (repo icons/*.svg, same files) and our
// own SVGs for the Qt standard icons (decision 4 in 08-ui-ux.md §20).
// Icons drawn with currentColor take the color of the text around them.

import type { CSSProperties } from "react";
import backup from "@icons/backup.svg";
import cloudSync from "@icons/cloud-sync.svg";
import controller from "@icons/controller.svg";
import desktopShortcut from "@icons/desktop_shortcut.svg";
import emptyStar from "@icons/emptystar.svg";
import heroic from "@icons/heroic.png";
import lock from "@icons/lock.svg";
import manageBackupsRaw from "@icons/manage_backups.svg?raw";
import moon from "@icons/moon.svg";
import newProfile from "@icons/new_profile.svg";
import note from "@icons/note.svg";
import notifyError from "@icons/notify_error.svg";
import notifySuccess from "@icons/notify_success.svg";
import openFolder from "@icons/open_folder.svg";
import playnite from "@icons/playnite.svg";
import restore from "@icons/restore.svg";
import settings from "@icons/settings.svg";
import star from "@icons/star.svg";
import steam from "@icons/steam.png";
import sun from "@icons/sun.svg";
import terminal from "@icons/terminal.svg";
import trash from "@icons/trash.svg";

export const ICONS = {
  backup,
  cloudSync,
  controller,
  desktopShortcut,
  emptyStar,
  heroic,
  lock,
  moon,
  newProfile,
  note,
  notifyError,
  notifySuccess,
  openFolder,
  playnite,
  restore,
  settings,
  star,
  steam,
  sun,
  terminal,
  trash,
} as const;

export type IconName = keyof typeof ICONS;

interface IconProps {
  name: IconName;
  size: number;
  className?: string;
  style?: CSSProperties;
}

/** A repo icon as an image (colors of its own). */
export function Icon({ name, size, className, style }: IconProps) {
  return (
    <img
      src={ICONS[name]}
      width={size}
      height={size}
      className={className}
      style={style}
      alt=""
      draggable={false}
    />
  );
}

/** The markup of an SVG file, inlined so currentColor follows the text color. */
function InlineSvg({ markup, size, className }: { markup: string; size: number; className?: string }) {
  // The file is ours (icons/manage_backups.svg), read at build time.
  const sized = markup.replace(/width="[^"]*"/, `width="${size}"`).replace(/height="[^"]*"/, `height="${size}"`);
  return <span className={`inline-svg ${className ?? ""}`} dangerouslySetInnerHTML={{ __html: sized }} />;
}

export function ManageBackupsIcon({ size }: { size: number }) {
  return <InlineSvg markup={manageBackupsRaw} size={size} />;
}

/** Title bar "minimize" (Qt SP_TitleBarMinButton). */
export function MinimizeGlyph({ size = 14 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" aria-hidden="true">
      <rect x="2" y="10" width="10" height="2" fill="currentColor" />
    </svg>
  );
}

/** Title bar "close" (Qt SP_TitleBarCloseButton). */
export function CloseGlyph({ size = 14 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" aria-hidden="true">
      <path d="M2.5 2.5 L11.5 11.5 M11.5 2.5 L2.5 11.5" stroke="currentColor" strokeWidth="2" strokeLinecap="square" />
    </svg>
  );
}

/** An open folder (Qt SP_FileDialogStart), for "Load from ZIP...". */
export function FolderGlyph({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M1.5 3.5 h4 l1.5 1.5 h6.5 v2 h-10 l-2 6 z" fill="#E8B64C" />
      <path d="M3.5 7 h11 l-2.2 6.5 h-11 z" fill="#F6CF6A" />
    </svg>
  );
}

/** The colored letter square used for profiles without a game icon in the
 *  browser preview (the 3.4 screenshot has the same fake icons). */
export function LetterIcon({ letter, color, size = 16 }: { letter: string; color: string; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <rect x="0.5" y="0.5" width="15" height="15" rx="3" fill={color} />
      <text x="8" y="11.6" textAnchor="middle" fontSize="9.5" fontWeight="700" fill="#FFFFFF" fontFamily="Segoe UI, Arial, sans-serif">
        {letter}
      </text>
    </svg>
  );
}

/** A blank document (Qt SP_FileIcon): the editor's icon when the profile
 *  has none. */
export function FileGlyph({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M3.5 1.5 h6 l3 3 v10 h-9 z" fill="#F4F4F4" stroke="#8A8A8A" strokeWidth="0.8" strokeLinejoin="round" />
      <path d="M9.5 1.5 v3 h3" fill="#D8D8D8" stroke="#8A8A8A" strokeWidth="0.8" strokeLinejoin="round" />
    </svg>
  );
}
