// cloudIcons.tsx — the line drawings of the Cloud panel: one color, the one
// of the text around them, on a 20 x 20 grid like the sections of the
// settings (gui_components/SettingsPages.tsx).

const CLOUD = "M6 15.5h8a3.3 3.3 0 0 0 .7-6.5A4.8 4.8 0 0 0 5.5 7.9 3.9 3.9 0 0 0 6 15.5Z";
const FOLDER = "M2.5 5h5l1.7 2h8.3v9h-15z";
const SCREEN = "M2.5 4h15v9.5h-15zM7 16.5h6M10 13.5v3";

const LINES = {
  // ---- What a row says
  upload: "M6 16H5.8a3.8 3.8 0 0 1-.4-7.5 4.8 4.8 0 0 1 9.3-.4A3.9 3.9 0 0 1 14.5 16H14M10 17v-6.5M7.5 12.5 10 10l2.5 2.5",
  download: "M6 16H5.8a3.8 3.8 0 0 1-.4-7.5 4.8 4.8 0 0 1 9.3-.4A3.9 3.9 0 0 1 14.5 16H14M10 10v6.5M7.5 14l2.5 2.5 2.5-2.5",
  exchange: "M7 16V4.5M4 7.5l3-3 3 3M13 4v11.5M10 12.5l3 3 3-3",
  partial: `${CLOUD}M10 8.7v2.6M10 13.3v.1`,
  same: `${CLOUD}M7.6 11.6l1.8 1.8 3.2-3.5`,
  both: "M8 8.5h4.7a2.1 2.1 0 0 0 .4-4.2 3.2 3.2 0 0 0-6-.6A2.4 2.4 0 0 0 8 8.5ZM4.5 7H2.5v7.5h15V8M7 17.5h6M10 14.5v3",
  cloud: CLOUD,
  local: SCREEN,
  offline: SCREEN,
  setup: "M8 12l4-4M9 5.5l1.5-1.5a3.9 3.9 0 0 1 5.5 5.5L14.5 11M11 14.5 9.5 16A3.9 3.9 0 0 1 4 10.5L5.5 9",
  empty: FOLDER,
  // ---- The buttons
  send: "M10 13V3.5M6.5 7 10 3.5 13.5 7M3.5 13v3.5h13V13",
  fetch: "M10 3v9.5M6.5 9 10 12.5 13.5 9M3.5 13v3.5h13V13",
  refresh: "M16.5 9A6.7 6.7 0 0 0 4.5 6M4 3v3.5h3.5M3.5 11a6.7 6.7 0 0 0 12 3M16 17v-3.5h-3.5",
  search: "M8.5 3.5a5 5 0 1 0 0 10 5 5 0 0 0 0-10ZM12.2 12.2 16.5 16.5",
  clear: "M5.5 5.5l9 9M14.5 5.5l-9 9",
  configure: "M3 6h7M14 6h3M12 4v4M3 14h3M10 14h7M8 12v4",
  connect: "M7 3v3.5M13 3v3.5M5 6.5h10V9a5 5 0 0 1-10 0ZM10 14v3.5",
  disconnect: "M7 3v3.5M13 3v3.5M8.5 6.5H15V9a5 5 0 0 1-.8 2.7M11.5 13.8A5 5 0 0 1 5 9V6.5M10 14v3.5M3 3l14 14",
  signOut: "M11.5 3.5h-8v13h8M8 10h9M13.5 6.5 17 10l-3.5 3.5",
  group: FOLDER,
  // ---- The windows of the services
  folder: FOLDER,
  more: "M7.5 5l5 5-5 5",
  working: "M10 6v4l2.5 2M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14Z",
  ok: "M6.7 10.2l2.3 2.3 4.4-4.8M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14Z",
  failed: "M7.6 7.6l4.8 4.8M12.4 7.6l-4.8 4.8M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14Z",
} as const;

export type CloudIconName = keyof typeof LINES;

export function CloudIcon({ name, size = 16 }: { name: CloudIconName; size?: number }) {
  return (
    <svg viewBox="0 0 20 20" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={LINES[name]} />
    </svg>
  );
}
