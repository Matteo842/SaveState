// lineIcons.tsx — every line drawing of the page: one color, the one of the
// text around it, on a 20 x 20 grid with lines 1.5 thick. The Cloud panel and
// the settings use them in all themes; the themes with `icons: line` use
// them also in place of the colored files of 3.x (svg_icons.tsx). A new
// drawing goes here, once.

import type { CSSProperties } from "react";

const CLOUD = "M6 15.5h8a3.3 3.3 0 0 0 .7-6.5A4.8 4.8 0 0 0 5.5 7.9 3.9 3.9 0 0 0 6 15.5Z";
/** Open at the bottom: room for the arrows. */
const OPEN_CLOUD = "M6 16H5.8a3.8 3.8 0 0 1-.4-7.5 4.8 4.8 0 0 1 9.3-.4A3.9 3.9 0 0 1 14.5 16H14";
const FOLDER = "M2.5 5h5l1.7 2h8.3v9h-15z";
const SCREEN = "M2.5 4h15v9.5h-15zM7 16.5h6M10 13.5v3";
const LINK = "M8 12l4-4M9 5.5l1.5-1.5a3.9 3.9 0 0 1 5.5 5.5L14.5 11M11 14.5 9.5 16A3.9 3.9 0 0 1 4 10.5L5.5 9";
const RING = "M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14Z";
const STAR = "M10.00 2.70L12.20 7.57L17.51 8.16L13.57 11.76L14.64 16.99L10.00 14.35L5.36 16.99L6.43 11.76L2.49 8.16L7.80 7.57Z";
const GEAR =
  "M8.14 3.93L8.28 1.93A8.25 8.25 0 0 1 11.72 1.93L11.86 3.93A6.35 6.35 0 0 1 14.33 5.36L16.13 4.48A8.25 8.25 0 0 1 17.85 7.45L16.19 8.57A6.35 6.35 0 0 1 16.19 11.43L17.85 12.55A8.25 8.25 0 0 1 16.13 15.52L14.33 14.64A6.35 6.35 0 0 1 11.86 16.07L11.72 18.07A8.25 8.25 0 0 1 8.28 18.07L8.14 16.07A6.35 6.35 0 0 1 5.67 14.64L3.87 15.52A8.25 8.25 0 0 1 2.15 12.55L3.81 11.43A6.35 6.35 0 0 1 3.81 8.57L2.15 7.45A8.25 8.25 0 0 1 3.87 4.48L5.67 5.36A6.35 6.35 0 0 1 8.14 3.93Z";

export const LINES = {
  // ---- Title bar
  controller:
    "M5.8 4.75h8.4c1.8 0 2.9 1.1 3.25 2.9l.95 5.3c.45 2.7-2.4 3.7-3.8 1.8L13 12.5H7l-1.6 2.25c-1.4 1.9-4.25.9-3.8-1.8l.95-5.3C2.9 5.85 4 4.75 5.8 4.75ZM7 7.25v3M5.5 8.75h3",
  settings: `${GEAR}M10 7.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Z`,
  cloudOption: GEAR,
  sun: "M10 6.8a3.2 3.2 0 1 0 0 6.4 3.2 3.2 0 0 0 0-6.4ZM15.6 10L17 10M13.96 13.96L14.95 14.95M10 15.6L10 17M6.04 13.96L5.05 14.95M4.4 10L3 10M6.04 6.04L5.05 5.05M10 4.4L10 3M13.96 6.04L14.95 5.05",
  moon: "M16.5 11.7A6.9 6.9 0 1 1 8.3 3.5 5.5 5.5 0 0 0 16.5 11.7Z",
  minimize: "M4.5 10h11",
  // ---- Home
  backup: "M3.5 5A1.5 1.5 0 0 1 5 3.5h8.2l3.3 3.3V15a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 15ZM7 3.5V7h5V3.5M6.5 16.5V11h7v5.5",
  restore: "M3.4 3.8v3.7h3.7M3.7 7.5a6.8 6.8 0 1 1-.4 3.6M10 6.6V10l2.6 1.6",
  manageBackups: "M5.25 2.75h9.5A1.25 1.25 0 0 1 16 4v12a1.25 1.25 0 0 1-1.25 1.25h-9.5A1.25 1.25 0 0 1 4 16V4a1.25 1.25 0 0 1 1.25-1.25ZM7.25 6.75h5.5M7.25 10h5.5M7.25 13.25h3",
  newProfile: "M10 4v12M4 10h12",
  findGames: "M8.5 2.75a5.75 5.75 0 1 0 0 11.5 5.75 5.75 0 0 0 0-11.5ZM12.7 12.7 17 17M6.7 7v3M5.2 8.5h3M10.9 7.5v.1M10.9 9.5v.1",
  steam: `${RING}M12.6 5.9a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8ZM7.3 11.2a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3ZM8.4 11.7l2.8-2.6M3.3 11.2l2.5 1.1`,
  openFolder: "M2.75 15.25v-10a1 1 0 0 1 1-1H7.5l1.75 2H15a1 1 0 0 1 1 1v1.5M2.75 15.25l2.1-5.7a1.2 1.2 0 0 1 1.15-.8h10.8a.8.8 0 0 1 .75 1.1l-1.75 4.9a1.2 1.2 0 0 1-1.15.8H3.2",
  cloudSync: `${OPEN_CLOUD}M8 17v-6M6.4 12.6 8 11l1.6 1.6M12 11v6M10.4 15.4 12 17l1.6-1.6`,
  terminal: "M4 3.75h12A1.25 1.25 0 0 1 17.25 5v10A1.25 1.25 0 0 1 16 16.25H4A1.25 1.25 0 0 1 2.75 15V5A1.25 1.25 0 0 1 4 3.75ZM6 7.5 8.5 10 6 12.5M10.5 12.75H14",
  star: STAR,
  emptyStar: STAR,
  note: "M4.75 3.25h10.5a1.5 1.5 0 0 1 1.5 1.5V12L12 16.75H4.75a1.5 1.5 0 0 1-1.5-1.5V4.75a1.5 1.5 0 0 1 1.5-1.5ZM16.75 12H13.5a1.5 1.5 0 0 0-1.5 1.5v3.25M6.5 7h7M6.5 10h4",
  lock: "M5.5 9h9a1.25 1.25 0 0 1 1.25 1.25v5.5A1.25 1.25 0 0 1 14.5 17h-9a1.25 1.25 0 0 1-1.25-1.25v-5.5A1.25 1.25 0 0 1 5.5 9ZM6.75 9V6.25a3.25 3.25 0 0 1 6.5 0V9M10 12v2",
  trash: "M3.5 5.5h13M8 5.5V4a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.5M5 5.5l.7 10a1.25 1.25 0 0 0 1.25 1.15h6.1a1.25 1.25 0 0 0 1.25-1.15l.7-10M8.25 8.75v4.75M11.75 8.75v4.75",
  // ---- Menus and windows
  desktopShortcut: "M11.5 3.5h5v5M16.5 3.5l-7 7M14.5 11.5v3.75a1.25 1.25 0 0 1-1.25 1.25h-8.5a1.25 1.25 0 0 1-1.25-1.25v-8.5A1.25 1.25 0 0 1 4.75 5.5H8.5",
  heroic: "M10 2.5l6 2v6c0 3.2-2.3 5.6-6 7-3.7-1.4-6-3.8-6-7v-6ZM10 6v7M7.75 11h4.5",
  minecraft: "M10 2.75l6.5 3.5v7.5l-6.5 3.5-6.5-3.5v-7.5ZM3.5 6.25l6.5 3.5 6.5-3.5M10 9.75v7.5",
  file: "M5.75 2.75h5.75l4 4V16a1.25 1.25 0 0 1-1.25 1.25h-8.5A1.25 1.25 0 0 1 4.5 16V4a1.25 1.25 0 0 1 1.25-1.25ZM11.5 2.75v4h4",
  back: "M9 4.5 3.5 10 9 15.5M3.5 10h13",
  warning: "M10 3.25 17.5 16.25h-15ZM10 8v4M10 14.1v.1",
  cloudOff: `${CLOUD}M8.5 10l3 3M11.5 10l-3 3`,
  // ---- Cloud panel: what a row says
  upload: `${OPEN_CLOUD}M10 17v-6.5M7.5 12.5 10 10l2.5 2.5`,
  download: `${OPEN_CLOUD}M10 10v6.5M7.5 14l2.5 2.5 2.5-2.5`,
  exchange: "M7 16V4.5M4 7.5l3-3 3 3M13 4v11.5M10 12.5l3 3 3-3",
  partial: `${CLOUD}M10 8.7v2.6M10 13.3v.1`,
  same: `${CLOUD}M7.6 11.6l1.8 1.8 3.2-3.5`,
  both: "M8 8.5h4.7a2.1 2.1 0 0 0 .4-4.2 3.2 3.2 0 0 0-6-.6A2.4 2.4 0 0 0 8 8.5ZM4.5 7H2.5v7.5h15V8M7 17.5h6M10 14.5v3",
  cloud: CLOUD,
  local: SCREEN,
  offline: SCREEN,
  setup: LINK,
  unlinked: LINK,
  empty: FOLDER,
  // ---- The buttons
  send: "M10 13V3.5M6.5 7 10 3.5 13.5 7M3.5 13v3.5h13V13",
  fetch: "M10 3v9.5M6.5 9 10 12.5 13.5 9M3.5 13v3.5h13V13",
  refresh: "M16.5 9A6.7 6.7 0 0 0 4.5 6M4 3v3.5h3.5M3.5 11a6.7 6.7 0 0 0 12 3M16 17v-3.5h-3.5",
  search: "M8.5 3.5a5 5 0 1 0 0 10 5 5 0 0 0 0-10ZM12.2 12.2 16.5 16.5",
  add: "M10 4v12M4 10h12",
  clear: "M5.5 5.5l9 9M14.5 5.5l-9 9",
  configure: "M3 6h7M14 6h3M12 4v4M3 14h3M10 14h7M8 12v4",
  connect: "M7 3v3.5M13 3v3.5M5 6.5h10V9a5 5 0 0 1-10 0ZM10 14v3.5",
  disconnect: "M7 3v3.5M13 3v3.5M8.5 6.5H15V9a5 5 0 0 1-.8 2.7M11.5 13.8A5 5 0 0 1 5 9V6.5M10 14v3.5M3 3l14 14",
  signOut: "M11.5 3.5h-8v13h8M8 10h9M13.5 6.5 17 10l-3.5 3.5",
  group: FOLDER,
  // ---- The windows of the services
  folder: FOLDER,
  more: "M7.5 5l5 5-5 5",
  working: `M10 6v4l2.5 2${RING}`,
  ok: `M6.7 10.2l2.3 2.3 4.4-4.8${RING}`,
  failed: `M7.6 7.6l4.8 4.8M12.4 7.6l-4.8 4.8${RING}`,
} as const;

export type LineName = keyof typeof LINES;

/** The filled parts. */
const FILLED: Partial<Record<LineName, string>> = {
  /** The A and B buttons. */
  controller: "M12 8.7a1 1 0 1 0 0 2 1 1 0 0 0 0-2ZM14.2 6.7a1 1 0 1 0 0 2 1 1 0 0 0 0-2Z",
  /** The cloud inside the gear. */
  cloudOption: "M7.7 13h4.7a2 2 0 0 0 .35-3.97A2.9 2.9 0 0 0 7.2 8.65 2.2 2.2 0 0 0 7.7 13Z",
  star: STAR,
};

/** Sun and moon leave 2 empty units on each side: cut away at 16 px, so their
 *  lines are as thick as those of the others at 20. */
const SMALL = 16;

interface LineIconProps {
  name: LineName;
  size?: number;
  className?: string;
  style?: CSSProperties;
}

export function LineIcon({ name, size = 16, className, style }: LineIconProps) {
  const cut = size <= SMALL && (name === "sun" || name === "moon");
  const filled = FILLED[name];
  return (
    <svg
      viewBox={cut ? "2 2 16 16" : "0 0 20 20"}
      width={size}
      height={size}
      className={className}
      style={style}
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={LINES[name]} />
      {filled && <path d={filled} fill="currentColor" stroke="none" />}
    </svg>
  );
}
