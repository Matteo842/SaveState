// theme.ts — the themes there are and the one on screen. Dark and Light are
// the blocks of themes.css; every other theme is a file (ui/src/themes/)
// whose variables go over those of its base.
//
// The settings keep one theme for each side, dark and light: the sun/moon
// button goes from one side to the other and finds the theme left there.

import { useSyncExternalStore } from "react";
import oled from "../themes/oled.json";
import { logLine } from "./log";
import { type IconStyle, readTheme, type Side, type Theme } from "./themeFile";
import { variablesOf } from "./themeColors";

const plain = (id: Side, name: string): Theme => ({ id, name, author: null, base: id, icons: "classic", colors: {}, details: {} });

export const DARK = plain("dark", "Dark");
export const LIGHT = plain("light", "Light");

/** Our own file, but read as any other: a mistake in it is told by the tests. */
function own(file: unknown): Theme[] {
  const { theme } = readTheme(file);
  return theme ? [theme] : [];
}

/** In the order of the settings. */
export const THEMES: readonly Theme[] = [DARK, LIGHT, ...own(oled)];

/** What `settings.json` remembers: the side in use, and the theme of each. */
export interface ThemeChoice {
  side: Side;
  dark: string;
  light: string;
}

export function choiceOf(info: { theme: string; themeDark: string; themeLight: string }): ThemeChoice {
  return { side: info.theme === "light" ? "light" : "dark", dark: info.themeDark, light: info.themeLight };
}

/** Told once each. */
const missing = new Set<string>();

/** The theme with this name on this side; without it, the plain one of the side. */
export function findTheme(id: string, side: Side): Theme {
  const found = THEMES.find((theme) => theme.id === id && theme.base === side);
  if (found) return found;
  if (!missing.has(id)) logLine("warning", `The theme ${JSON.stringify(id.slice(0, 60))} is not among the ${side} ones: ${side} is used`);
  missing.add(id);
  return side === "light" ? LIGHT : DARK;
}

export const themeOf = (choice: ThemeChoice): Theme => findTheme(choice[choice.side], choice.side);

let shown: Theme = DARK;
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
  for (const changed of watchers) changed();
}

function watch(changed: () => void): () => void {
  watchers.add(changed);
  return () => watchers.delete(changed);
}

/** The icons of the theme on screen. */
export function useShownIcons(): IconStyle {
  return useSyncExternalStore(watch, () => shown.icons);
}
