// svg_icons.tsx — the icons of 3.x (repo icons/*.svg, same files) and our
// own SVGs for the Qt standard icons (decision 4 in 08-ui-ux.md §20).
// Icons drawn with currentColor take the color of the text around them.
//
// A theme with `icons: line` shows the line drawings (lineIcons.tsx) in their
// place: it is decided here and nowhere else (decision 25).

import { createContext, use, type CSSProperties } from "react";
import autoBackupRaw from "@icons/auto_backup_illustration.svg?raw";
import backup from "@icons/backup.svg";
import cloud from "@icons/cloud.svg";
import cloudDesync from "@icons/cloud-desync.svg";
import cloudLocal from "@icons/cloud-local.svg";
import cloudOption from "@icons/cloud-option.svg";
import cloudSync from "@icons/cloud-sync.svg";
import configure from "@icons/configure.svg";
import controller from "@icons/controller.svg";
import desktopShortcut from "@icons/desktop_shortcut.svg";
import emptyStar from "@icons/emptystar.svg";
import exit from "@icons/exit.svg";
import findGames from "@icons/find_games.svg";
import heroic from "@icons/heroic.png";
import local from "@icons/local.svg";
import lock from "@icons/lock.svg";
import manageBackupsRaw from "@icons/manage_backups.svg?raw";
import moon from "@icons/moon.svg";
import newProfile from "@icons/new_profile.svg";
import note from "@icons/note.svg";
import notifyError from "@icons/notify_error.svg";
import notifySuccess from "@icons/notify_success.svg";
import openFolder from "@icons/open_folder.svg";
import overridesRaw from "@icons/overrides_illustration.svg?raw";
import playnite from "@icons/playnite.svg";
import restore from "@icons/restore.svg";
import settings from "@icons/settings.svg";
import star from "@icons/star.svg";
import steam from "@icons/steam.png";
import steamCloudNo from "@icons/steam-cloud-no.svg";
import steamCloudYes from "@icons/steam-cloud-yes.svg";
import sun from "@icons/sun.svg";
import terminal from "@icons/terminal.svg";
import terminalDev from "@icons/terminalDev.svg";
import trashRaw from "@icons/trash.svg?raw";
import { useShownIcons } from "../common/theme";
import type { IconStyle } from "../common/themeFile";
import { LineIcon, type LineName } from "./lineIcons";

export const ICONS = {
  backup,
  cloud,
  cloudDesync,
  cloudLocal,
  cloudOption,
  cloudSync,
  configure,
  controller,
  desktopShortcut,
  emptyStar,
  exit,
  findGames,
  heroic,
  local,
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
  steamCloudNo,
  steamCloudYes,
  sun,
  terminal,
  terminalDev,
} as const;

export type IconName = keyof typeof ICONS;

/** The line drawing of each icon, and the variable of its color when it is
 *  not the one of the text around it. null: a logo, the same in all themes. */
export const LINE_OF: Record<IconName, { line: LineName; color?: string } | null> = {
  backup: { line: "backup" },
  cloud: { line: "cloud" },
  cloudDesync: { line: "cloudOff" },
  cloudLocal: { line: "local" },
  cloudOption: { line: "cloudOption" },
  cloudSync: { line: "cloudSync" },
  configure: { line: "configure" },
  controller: { line: "controller" },
  desktopShortcut: { line: "desktopShortcut" },
  emptyStar: { line: "emptyStar", color: "--icon-star-empty" },
  exit: { line: "signOut" },
  findGames: { line: "findGames" },
  heroic: { line: "heroic" },
  local: { line: "local" },
  lock: { line: "lock", color: "--icon-lock" },
  moon: { line: "moon" },
  newProfile: { line: "newProfile" },
  note: { line: "note", color: "--icon-note" },
  notifyError: { line: "failed", color: "--cloud-failed" },
  notifySuccess: { line: "ok", color: "--cloud-on" },
  openFolder: { line: "openFolder" },
  playnite: { line: "controller" },
  restore: { line: "restore" },
  settings: { line: "settings" },
  star: { line: "star", color: "--icon-star" },
  steam: { line: "steam" },
  steamCloudNo: { line: "cloudOff", color: "--status-text" },
  steamCloudYes: { line: "same", color: "--cloud-on" },
  sun: { line: "sun" },
  terminal: { line: "terminal" },
  terminalDev: { line: "terminal", color: "--group-mark" },
};

/** The preview of a theme has its own icons, not those of the window. */
export const IconStyleContext = createContext<IconStyle | null>(null);

function useLines(): boolean {
  const shown = useShownIcons();
  return (use(IconStyleContext) ?? shown) === "line";
}

interface IconProps {
  name: IconName;
  size: number;
  className?: string;
  style?: CSSProperties;
}

/** A repo icon as an image (colors of its own), or its line drawing. */
export function Icon({ name, size, className, style }: IconProps) {
  const drawing = LINE_OF[name];
  if (useLines() && drawing) {
    const color = drawing.color && `var(${drawing.color})`;
    return <LineIcon name={drawing.line} size={size} className={className} style={color ? { color, ...style } : style} />;
  }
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
  if (useLines()) return <LineIcon name="manageBackups" size={size} />;
  return <InlineSvg markup={manageBackupsRaw} size={size} />;
}

const ILLUSTRATIONS = { autoBackup: autoBackupRaw, overrides: overridesRaw } as const;

/** The line drawings of the profile editor (`.illustration` sizes and colors them). */
export function Illustration({ name, title }: { name: keyof typeof ILLUSTRATIONS; title: string }) {
  // Our own files, read at build time.
  return <span className="illustration" title={title} dangerouslySetInnerHTML={{ __html: ILLUSTRATIONS[name] }} />;
}

const TRASH = trashRaw.replace("#FFFFFF", "currentColor");

/** The trash can of 3.x (icons/trash.svg is white), in the color of the text
 *  around it: white on a light row nobody could see it. */
export function TrashIcon({ size }: { size: number }) {
  if (useLines()) return <LineIcon name="trash" size={size} />;
  return <InlineSvg markup={TRASH} size={size} />;
}

/** "+": one more, or all of them. */
export function PlusGlyph({ size = 12 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 12 12" aria-hidden="true">
      <path d="M6 1.5 V10.5 M1.5 6 H10.5" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}

/** A yellow triangle with "!": something to check. Its dark line keeps it
 *  readable in the light theme. */
export function WarningGlyph({ size = 16 }: { size?: number }) {
  if (useLines()) return <LineIcon name="warning" size={size} style={{ color: "var(--cloud-warning)" }} />;
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M8 1.8 L14.8 14 H1.2 Z" fill="#FFC43D" stroke="#1B1F27" strokeWidth="1.2" strokeLinejoin="round" />
      <path d="M8 6 V9.6 M8 11.9 V12" stroke="#1B1F27" strokeWidth="1.7" strokeLinecap="round" />
    </svg>
  );
}

/** An arrow to the left: "Back". */
export function BackGlyph({ size = 14 }: { size?: number }) {
  if (useLines()) return <LineIcon name="back" size={size} />;
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" aria-hidden="true">
      <path d="M6.5 2 L1.5 7 L6.5 12 M1.5 7 H12.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

export function MinusGlyph({ size = 12 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 12 12" aria-hidden="true">
      <path d="M1.5 6 H10.5" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
    </svg>
  );
}

/** Two sheets: "Copy". */
export function CopyGlyph({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" aria-hidden="true">
      <path d="M10.5 4.5 V2.5 a1 1 0 0 0 -1 -1 h-6 a1 1 0 0 0 -1 1 v7 a1 1 0 0 0 1 1 h2" />
      <rect x="5.5" y="4.5" width="8" height="10" rx="1" />
    </svg>
  );
}

/** A block of grass, for "Select from Minecraft World...". */
export function GrassBlockGlyph({ size = 16 }: { size?: number }) {
  if (useLines()) return <LineIcon name="minecraft" size={size} />;
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" shapeRendering="crispEdges" aria-hidden="true">
      <rect x="1" y="1" width="14" height="14" fill="#8A5A36" />
      <path d="M3 9 h2 v2 h-2 z M9 8 h2 v2 h-2 z M6 12 h2 v2 h-2 z M12 11 h2 v2 h-2 z" fill="#6E4527" />
      <path d="M1 1 h14 v5 h-2 v2 h-2 v-2 h-3 v1 h-2 v-1 h-2 v2 h-2 v-2 h-1 z" fill="#5FA83A" />
      <path d="M3 2 h3 v1 h-3 z M9 3 h3 v1 h-3 z" fill="#7CC653" />
    </svg>
  );
}

/** Title bar "minimize" (Qt SP_TitleBarMinButton). */
export function MinimizeGlyph({ size = 14 }: { size?: number }) {
  if (useLines()) return <LineIcon name="minimize" size={size} />;
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" aria-hidden="true">
      <rect x="2" y="10" width="10" height="2" fill="currentColor" />
    </svg>
  );
}

/** Title bar "close" (Qt SP_TitleBarCloseButton). */
export function CloseGlyph({ size = 14 }: { size?: number }) {
  if (useLines()) return <LineIcon name="clear" size={size} />;
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" aria-hidden="true">
      <path d="M2.5 2.5 L11.5 11.5 M11.5 2.5 L2.5 11.5" stroke="currentColor" strokeWidth="2" strokeLinecap="square" />
    </svg>
  );
}

/** A folder with lines of text on it, for "Open Log Folder": in the color of
 * the text around it, as the cross next to it. */
export function LogFolderGlyph({ size = 14 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      aria-hidden="true"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M1.7 12.6 V3.4 h4.2 l1.6 1.8 h6.8 v7.4 z" />
      <path d="M4.6 8 h6.8 M4.6 10.3 h4.4" />
    </svg>
  );
}

/** An open folder (Qt SP_FileDialogStart), for "Load from ZIP...". */
export function FolderGlyph({ size = 16 }: { size?: number }) {
  if (useLines()) return <LineIcon name="folder" size={size} />;
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M1.5 3.5 h4 l1.5 1.5 h6.5 v2 h-10 l-2 6 z" fill="#E8B64C" />
      <path d="M3.5 7 h11 l-2.2 6.5 h-11 z" fill="#F6CF6A" />
    </svg>
  );
}

/** A blank document (Qt SP_FileIcon): the editor's icon when the profile
 *  has none. */
export function FileGlyph({ size = 16 }: { size?: number }) {
  if (useLines()) return <LineIcon name="file" size={size} />;
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
      <path d="M3.5 1.5 h6 l3 3 v10 h-9 z" fill="#F4F4F4" stroke="#8A8A8A" strokeWidth="0.8" strokeLinejoin="round" />
      <path d="M9.5 1.5 v3 h3" fill="#D8D8D8" stroke="#8A8A8A" strokeWidth="0.8" strokeLinejoin="round" />
    </svg>
  );
}
