// themeColors.ts — from the few colors of a theme to all the variables of
// themes.css. A theme says 14 main colors at most; the table RULES says how
// each variable comes from them. A variable changes only when the theme has
// another color than its base for one of those it is made of: without them
// nothing changes, and the theme looks as its base.

import { fullHex, mix as mixOf, readable, seeThrough, textOn } from "./colors";

/** The main colors, as they are in Dark and Light: the variable of
 *  themes.css they come from is in MAIN_VARIABLES. */
export const BASE_COLORS = {
  dark: {
    window: "#2d2d2d",
    bar: "#0d0d0d",
    surface: "#2d2d2d",
    field: "#3c3c3c",
    button: "#4a4a4a",
    text: "#f0f0f0",
    mutedText: "#a0a0a0",
    border: "#666666",
    line: "#555555",
    accent: "#a10808",
    info: "#2980b9",
    ok: "#27ae60",
    warning: "#ffa500",
    danger: "#aa0000",
  },
  light: {
    window: "#f4f5f7",
    bar: "#ffffff",
    surface: "#f4f5f7",
    field: "#ffffff",
    button: "#ffffff",
    text: "#1f2024",
    mutedText: "#5a5d66",
    border: "#c9ccd3",
    line: "#d6d9df",
    accent: "#4f46e5",
    info: "#1565c0",
    ok: "#2e7d32",
    warning: "#b45309",
    danger: "#e5484d",
  },
} as const;

export type ColorName = keyof (typeof BASE_COLORS)["dark"];
type Palette = Record<ColorName, string>;

/** Where each main color is in themes.css. */
export const MAIN_VARIABLES: Record<ColorName, string> = {
  window: "widget-bg",
  bar: "titlebar-bg",
  surface: "dialog-bg",
  field: "input-bg",
  button: "button-bg",
  text: "text",
  mutedText: "status-text",
  border: "button-border",
  line: "group-border",
  accent: "accent",
  info: "backup-text",
  ok: "restore-text",
  warning: "cloud-warning",
  danger: "danger-bg",
};

/** WCAG AA: for texts, and for icons and the borders of what is pressed. */
export const TEXT_CONTRAST = 4.5;
export const MARK_CONTRAST = 3;

interface Rule {
  from: ColorName[];
  make: (colors: Palette) => string;
}

/** The color itself. */
const same = (name: ColorName): Rule => ({ from: [name], make: (colors) => colors[name] });
/** `percent` of the second in the first. */
const mix = (first: ColorName, second: ColorName, percent: number): Rule => ({
  from: [first, second],
  make: (colors) => mixOf(colors[first], colors[second], percent),
});
/** Seen through: `solid` from 0 to 1. */
const veil = (name: ColorName, solid: number): Rule => ({ from: [name], make: (colors) => seeThrough(colors[name], solid) });
/** The color as a text (or a mark) on another: a bit lighter or darker when it would not be read. */
const ink = (name: ColorName, on: ColorName, least = TEXT_CONTRAST): Rule => ({
  from: [name, on],
  make: (colors) => readable(colors[name], colors[on], least),
});
/** The color as the background of white words, `percent` darker (or lighter, below 0). */
const fill = (name: ColorName, percent = 0): Rule => ({
  from: [name],
  make: (colors) => {
    const full = readable(colors[name], "#ffffff", TEXT_CONTRAST);
    return percent < 0 ? mixOf(full, "#ffffff", -percent) : mixOf(full, "#000000", percent);
  },
});
/** White or black, what reads better on it. */
const on = (name: ColorName): Rule => ({ from: [name], make: (colors) => textOn(colors[name]) });
/** Always white: on what `fill` makes. */
const white = (name: ColorName): Rule => ({ from: [name], make: () => "#ffffff" });

export const RULES = {
  // ---- The window
  "widget-bg": same("window"),
  text: same("text"),
  label: mix("text", "window", 7),
  "status-text": same("mutedText"),
  accent: same("accent"),
  "accent-text": on("accent"),
  "group-border": same("line"),
  "group-title": mix("text", "window", 7),
  "group-mark": ink("accent", "window", MARK_CONTRAST),
  "statusbar-bg": same("window"),
  "status-border": same("line"),
  "separator-text": same("mutedText"),
  "separator-line": same("line"),
  "dimmed-text": mix("window", "text", 40),
  "dimmed-input-bg": mix("field", "window", 50),
  illustration: mix("text", "window", 28),

  // ---- Title bar
  "titlebar-bg": same("bar"),
  "titlebar-border": same("line"),
  "titlebar-text": ink("text", "bar"),
  "titlebar-glyph": ink("mutedText", "bar"),
  "titlebar-hover": veil("text", 0.14),
  "titlebar-active": veil("text", 0.2),
  "titlebar-close-hover": fill("danger"),
  "titlebar-close-hover-glyph": white("danger"),

  // ---- Fields and buttons
  "input-bg": same("field"),
  "input-border": same("border"),
  "list-border": same("line"),
  "button-bg": same("button"),
  "button-border": same("border"),
  "button-hover-bg": mix("button", "text", 10),
  "button-hover-border": mix("border", "text", 35),
  "button-pressed-bg": mix("button", "text", 16),
  "button-disabled-bg": mix("button", "window", 50),
  "button-disabled-text": mix("window", "text", 40),
  "button-disabled-border": mix("window", "border", 50),
  "checkbox-bg": same("field"),
  "checkbox-border": same("border"),
  "switch-off": ink("border", "window", MARK_CONTRAST),
  "switch-on": fill("ok"),
  "switch-knob": white("ok"),
  "save-bg": fill("ok"),
  "save-border": fill("ok", 15),
  "save-hover-bg": fill("ok", 12),
  "save-text": white("ok"),
  "danger-bg": fill("danger"),
  "danger-hover-bg": fill("danger", 12),
  "danger-text": white("danger"),
  "cancel-bg": fill("danger", 15),
  "cancel-border": ink("danger", "window", MARK_CONTRAST),
  "cancel-text": white("danger"),
  "cancel-hover-bg": fill("danger"),
  "cancel-hover-border": ink("danger", "window"),

  // ---- Lists
  "header-bg": mix("field", "window", 50),
  "header-text": mix("text", "window", 7),
  "header-line": same("accent"),
  "header-separator": same("line"),
  "row-line": mix("field", "line", 60),
  "grid-line": mix("field", "line", 40),
  "row-selected-bg": mix("field", "accent", 12),
  "row-selected-text": same("text"),
  "row-selected-bar": ink("accent", "field", MARK_CONTRAST),
  "cell-hover-bg": mix("field", "text", 10),
  "cell-hover-border": mix("border", "text", 35),
  "scroll-track": mix("window", "field", 30),
  "scroll-handle": mix("window", "text", 22),
  "scroll-handle-border": same("accent"),
  "scroll-handle-hover": mix("window", "text", 32),
  "scroll-handle-hover-border": mix("accent", "text", 15),
  "game-row-line": mix("field", "line", 50),
  "game-path-found": ink("ok", "field"),
  "game-path-missing": ink("danger", "field"),
  "process-detected": ink("ok", "field"),

  // ---- Backup, Restore, Manage Backups
  "action-bg": same("button"),
  "action-border": same("border"),
  "action-pressed-bg": mix("button", "text", 16),
  "action-disabled-bg": mix("button", "window", 50),
  "action-disabled-border": mix("window", "border", 50),
  "action-disabled-text": mix("window", "text", 40),
  "backup-text": ink("info", "button"),
  "restore-text": ink("ok", "button"),
  "manage-text": mix("text", "button", 7),
  "backup-hover-bg": mix("button", "info", 14),
  "restore-hover-bg": mix("button", "ok", 14),
  "manage-hover-bg": mix("button", "text", 10),
  "backup-hover-border": ink("info", "button", MARK_CONTRAST),
  "restore-hover-border": ink("ok", "button", MARK_CONTRAST),
  "manage-hover-border": mix("border", "text", 35),
  "toggle-text": mix("text", "button", 40),
  "toggle-hover-text": ink("info", "button"),
  "toggle-hover-bg": veil("text", 0.1),

  // ---- Log, notes of a version, updates
  "log-button-hover": mix("window", "text", 14),
  "log-button-pressed": mix("window", "text", 22),
  "log-bg": same("field"),
  "log-text": ink("text", "field"),
  "log-debug": ink("mutedText", "field"),
  "log-warning": ink("warning", "field"),
  "log-error": ink("danger", "field"),
  "notes-bg": same("field"),
  "notes-border": same("line"),
  "notes-code-bg": mix("field", "text", 10),
  "notes-link": ink("info", "field"),
  "update-problem": ink("warning", "surface"),
  "update-bar": fill("ok", 20),
  "update-bar-text": white("ok"),
  "update-bar-border": ink("ok", "surface", MARK_CONTRAST),
  "update-ready": ink("ok", "bar", MARK_CONTRAST),
  "update-ring": veil("ok", 0.3),
  "update-downloaded": ink("warning", "bar", MARK_CONTRAST),
  "update-failed": ink("danger", "bar", MARK_CONTRAST),
  "found-text": ink("ok", "surface"),

  // ---- Empty list
  "empty-title": mix("text", "window", 7),
  "empty-text": same("mutedText"),
  "empty-border": ink("border", "window", MARK_CONTRAST),

  // ---- Windows, menus, messages
  "dialog-bg": same("surface"),
  "dialog-border": same("border"),
  "menu-bg": same("surface"),
  "menu-border": same("border"),
  "menu-text": ink("text", "surface"),
  "menu-hover-bg": fill("accent"),
  "menu-hover-text": white("accent"),
  "menu-disabled-text": mix("surface", "text", 40),
  "menu-separator": same("line"),
  "message-information": ink("info", "surface", MARK_CONTRAST),
  "message-warning": ink("warning", "surface", MARK_CONTRAST),
  "message-critical": ink("danger", "surface", MARK_CONTRAST),
  "message-icon-text": same("surface"),
  "message-warning-text": same("surface"),
  "path-error-border": ink("danger", "field", MARK_CONTRAST),
  "path-error-bg": mix("field", "danger", 15),
  "path-warning-border": ink("warning", "field", MARK_CONTRAST),
  "path-warning-bg": mix("field", "warning", 12),
  "badge-good-bg": fill("ok"),
  "badge-good-text": white("ok"),
  "badge-grey-bg": mix("surface", "text", 20),
  "badge-grey-text": same("text"),
  "badge-unknown-bg": mix("surface", "text", 10),
  "badge-unknown-text": mix("text", "surface", 10),
  "count-error": ink("danger", "surface"),
  "count-warning": ink("warning", "surface"),
  "count-good": ink("ok", "surface"),
  "preview-bg": mix("field", "window", 50),
  "preview-border": same("border"),
  "script-done": ink("ok", "surface"),
  "script-playnite": ink("info", "surface"),
  "script-heroic": ink("warning", "surface"),
  "code-bg": same("field"),
  "code-border": same("border"),
  "code-text": ink("ok", "field"),
  "code-text-heroic": ink("warning", "field"),

  // ---- The note of a profile
  "note-popup-bg": veil("surface", 0.92),
  "note-popup-border": same("border"),
  "note-popup-text": ink("text", "surface"),
  "note-edit-bg": same("surface"),
  "note-edit-border": same("accent"),
  "note-field-bg": same("field"),
  "note-field-border": same("border"),

  // ---- The bar at the bottom while SaveState works
  "busy-track": same("window"),
  "busy-empty": mix("window", "text", 12),
  "busy-lit": ink("accent", "window", MARK_CONTRAST),
  "busy-dim": mix("window", "accent", 45),
  "busy-head": mix("accent", "text", 40),
  "busy-apple": ink("ok", "window", MARK_CONTRAST),

  // ---- Backups: the lock
  "lock-on-bg": fill("info"),

  // ---- Cloud
  "cloud-on": ink("ok", "window"),
  "cloud-failed": ink("danger", "window"),
  "cloud-grey": same("mutedText"),
  "cloud-help": same("mutedText"),
  "cloud-warning": ink("warning", "window"),
  "cloud-upload": ink("info", "field"),
  "upload-track": mix("field", "text", 14),
  "usage-fill": mix("field", "accent", 55),
  "space-fill": same("info"),
  "space-full": same("warning"),

  // ---- Settings
  "set-hover": mix("window", "text", 6),
  "set-open": mix("window", "text", 11),

  // ---- Controller
  "pad-focus": ink("info", "window", MARK_CONTRAST),
  "pad-on": ink("ok", "window"),
  "pad-off": ink("danger", "window"),
  "pad-hint": same("mutedText"),
  "pad-tab-bg": mix("window", "bar", 50),
  "pad-card-bg": same("field"),
  "pad-mark": ink("info", "field"),
  "pad-mark-bg": mix("field", "info", 20),
  "pad-switch-off": ink("border", "window", MARK_CONTRAST),
  "pad-switch-on": fill("ok"),

  // ---- Choice of the language
  "lang-bg": same("window"),
  "lang-text": same("text"),
  "lang-hint": same("mutedText"),
  "lang-input-bg": same("field"),
  "lang-input-border": same("border"),
  "lang-input-focus": mix("border", "text", 50),
  "lang-tile-bg": same("field"),
  "lang-tile-hover-bg": mix("field", "text", 10),
  "lang-tile-border": same("line"),
  "lang-tile-hover-border": mix("border", "text", 35),
  "lang-tile-current": ink("accent", "field", MARK_CONTRAST),
  "lang-close": same("mutedText"),
  "lang-close-hover": same("text"),

  // ---- Notifications
  "toast-bg": same("surface"),
  "toast-border": same("line"),
  "toast-app": same("mutedText"),
  "toast-close": same("mutedText"),
  "toast-title": ink("text", "surface"),
  "toast-text": mix("text", "surface", 15),
  "toast-synced": ink("info", "surface"),
  "toast-failed": ink("warning", "surface"),

  // ---- Line icons with a color of their own
  "icon-star": ink("warning", "field", MARK_CONTRAST),
  "icon-star-empty": ink("border", "field", MARK_CONTRAST),
  "icon-lock": ink("warning", "field", MARK_CONTRAST),
  "icon-note": ink("warning", "field", MARK_CONTRAST),
} satisfies Record<string, Rule>;

/** What a theme takes from its base as it is: shadows and the words over them. */
export const FROM_BASE = ["overlay-bg", "overlay-text", "dialog-backdrop"] as const;

/** The single variables a theme can change by name (`details`). */
export type DetailName = keyof typeof RULES | (typeof FROM_BASE)[number];
export const DETAILS: readonly DetailName[] = [...(Object.keys(RULES) as (keyof typeof RULES)[]), ...FROM_BASE];

interface Colored {
  base: "dark" | "light";
  colors: Partial<Record<ColorName | "glow", string>>;
  details: Partial<Record<DetailName, string>>;
}

/** The color of one variable by its rule, also when the theme does not touch
 *  it: Dark and Light have there about the same one. */
export function byRule(name: keyof typeof RULES, { base, colors }: Pick<Colored, "base" | "colors">): string {
  return RULES[name].make({ ...BASE_COLORS[base], ...ownColors({ base, colors }) });
}

/** The variables to put over those of the base: `--name` and its color. */
export function variablesOf({ base, colors, details }: Colored): Record<string, string> {
  const own = ownColors({ base, colors });
  const palette: Palette = { ...BASE_COLORS[base], ...own };
  const variables: Record<string, string> = {};
  for (const [name, rule] of Object.entries<Rule>(RULES)) {
    if (rule.from.some((color) => own[color] !== undefined)) variables[`--${name}`] = rule.make(palette);
  }
  if (colors.glow) variables["--glow"] = colors.glow;
  for (const [name, color] of Object.entries(details)) variables[`--${name}`] = color;
  return variables;
}

/** The details that take the place of what comes from this main color. */
export function detailsOver(name: ColorName, details: Colored["details"]): DetailName[] {
  const rules: Partial<Record<DetailName, Rule>> = RULES;
  return (Object.keys(details) as DetailName[]).filter((detail) => rules[detail]?.from.includes(name));
}

/** The main colors that are not those of the base, whole (`#rrggbb`): so
 *  Dark exported with all its colors is still Dark. */
export function ownColors({ base, colors }: Pick<Colored, "base" | "colors">): Partial<Palette> {
  const own: Partial<Palette> = {};
  for (const [name, plain] of Object.entries(BASE_COLORS[base]) as [ColorName, string][]) {
    const color = colors[name] && fullHex(colors[name]);
    if (color && color !== plain) own[name] = color;
  }
  return own;
}
