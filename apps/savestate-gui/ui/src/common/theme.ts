// theme.ts — the themes there are and the one on screen. Dark and Light are
// the blocks of themes.css; every other theme is a file (ours in
// ui/src/themes/, those of the user in the folder `themes` of the
// configuration) whose variables go over those of its base.
//
// The settings keep one theme for each side, dark and light: the sun/moon
// button goes from one side to the other and finds the theme left there.

import { useSyncExternalStore } from "react";
import oled from "../themes/oled.json";
import { tr } from "./i18n";
import { logLine } from "./log";
import type { ThemeFile, ThemesInUse } from "../api/types";
import { variablesOf } from "./themeColors";
import { type IconStyle, readTheme, readThemeText, type Side, type Theme } from "./themeFile";
import { isUnreadable } from "./themeReading";

const plain = (id: Side, name: string): Theme => ({ id, name, author: null, base: id, icons: "classic", colors: {}, details: {} });

export const DARK = plain("dark", "Dark");
export const LIGHT = plain("light", "Light");

/** Our own file, but read as any other: a mistake in it is told by the tests. */
function ours(file: unknown): Theme[] {
  const { theme } = readTheme(file);
  return theme ? [theme] : [];
}

/** Those of SaveState, in the order of the settings. */
export const THEMES: readonly Theme[] = [DARK, LIGHT, ...ours(oled)];

/** Dark and Light are words, the name of the others is a name. */
export function themeName({ id, name }: Theme): string {
  if (id === "dark") return tr("Dark");
  return id === "light" ? tr("Light") : name;
}

// ---- The themes of the user ----------------------------------------------

let ofUser: readonly Theme[] = [];
/** Also the files that cannot be used: a new theme never goes over them. */
let files: ReadonlySet<string> = new Set();
const listWatchers = new Set<() => void>();

function setList(themes: Theme[]): void {
  ofUser = themes.sort((one, other) => one.name.localeCompare(other.name) || (one.id < other.id ? -1 : 1));
  for (const changed of listWatchers) changed();
}

/** The folder of the user, read by Rust. Nobody checked these files: the ones
 *  that are not themes are left out, and the log says why. */
export function setUserThemes(list: readonly ThemeFile[]): void {
  const themes: Theme[] = [];
  for (const { id, text } of list) {
    if (text === null) continue;
    const { theme, problems } = readThemeText(text);
    const taken = THEMES.some((one) => one.id === id);
    if (taken) problems.push("SaveState has a theme with this name");
    const used = theme !== null && !taken;
    if (problems.length > 0) {
      logLine("warning", `The theme file ${id}.json is ${used ? "used, but" : "not used:"} ${problems.slice(0, 5).join("; ")}`);
    }
    // The name of the file is the one that counts: somebody copied it.
    if (used) themes.push({ ...theme, id });
  }
  files = new Set(list.map(({ id }) => id));
  setList(themes);
}

/** A theme just written, new or in place of the one with its id. */
export function putUserTheme(theme: Theme): void {
  files = new Set([...files, theme.id]);
  setList([...ofUser.filter(({ id }) => id !== theme.id), theme]);
}

export function dropUserTheme(gone: string): void {
  files = new Set([...files].filter((id) => id !== gone));
  setList(ofUser.filter(({ id }) => id !== gone));
}

export const userThemes = (): readonly Theme[] => ofUser;
export const isOfUser = ({ id }: Theme): boolean => ofUser.some((one) => one.id === id);
/** The names a new theme cannot have. */
export const takenIds = (): ReadonlySet<string> => new Set([...THEMES.map(({ id }) => id), ...files]);

export function useUserThemes(): readonly Theme[] {
  return useSyncExternalStore(watchList, userThemes);
}

function watchList(changed: () => void): () => void {
  listWatchers.add(changed);
  return () => listWatchers.delete(changed);
}

// ---- The choice ----------------------------------------------------------

/** What `settings.json` remembers: the side in use, and the theme of each. */
export interface ThemeChoice {
  side: Side;
  dark: string;
  light: string;
}

export function choiceOf(info: ThemesInUse): ThemeChoice {
  return { side: info.theme === "light" ? "light" : "dark", dark: info.themeDark, light: info.themeLight };
}

/** Told once each. */
const missing = new Set<string>();

/** The theme with this name on this side; without it, the plain one of the
 *  side. `own`: the themes of the user (for useMemo). */
export function findTheme(id: string, side: Side, own = ofUser): Theme {
  const found = [...THEMES, ...own].find((theme) => theme.id === id && theme.base === side);
  if (found) return found;
  if (!missing.has(id)) logLine("warning", `The theme ${JSON.stringify(id.slice(0, 60))} is not among the ${side} ones: ${side} is used`);
  missing.add(id);
  return side === "light" ? LIGHT : DARK;
}

export const themeOf = (choice: ThemeChoice, own = ofUser): Theme => findTheme(choice[choice.side], choice.side, own);

// ---- On screen -----------------------------------------------------------

let shown: Theme = DARK;
/** Its words cannot be read. */
let unreadable = false;
const watchers = new Set<() => void>();

/** Puts a theme on the whole window, at once. */
export function showTheme(theme: Theme): void {
  const { style, dataset } = document.documentElement;
  for (const name of Array.from(style).filter((one) => one.startsWith("--"))) style.removeProperty(name);
  for (const [name, color] of Object.entries(variablesOf(theme))) style.setProperty(name, color);
  dataset.theme = theme.base;
  dataset.icons = theme.icons;
  if (theme.colors.glow) dataset.glow = "";
  else delete dataset.glow;
  shown = theme;
  unreadable = isUnreadable(theme);
  for (const changed of watchers) changed();
}

function watch(changed: () => void): () => void {
  watchers.add(changed);
  return () => watchers.delete(changed);
}

export const shownTheme = (): Theme => shown;

/** Also the one being made in the editor. */
export function useShownTheme(): Theme {
  return useSyncExternalStore(watch, shownTheme);
}

/** What must be read in any case (a question, the way back) then uses the
 *  plain colors of the side: `data-theme` on it. undefined: no need. */
export function useSafeSide(): Side | undefined {
  return useSyncExternalStore(watch, () => (unreadable ? shown.base : undefined));
}

/** The icons of the theme on screen. */
export function useShownIcons(): IconStyle {
  return useSyncExternalStore(watch, () => shown.icons);
}
