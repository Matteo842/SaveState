// themeFile.ts — the format of a theme (docs/rust-rewrite/12-temi.md) and
// how it is read. A theme is data, never CSS: names and hex colors. The files
// of the users come from strangers, so nothing passes that is not
// checked here: only the keys written below, only hex colors, short texts.

import { HEX, HEX_ALPHA } from "./colors";
import { BASE_COLORS, DETAILS, type ColorName, type DetailName } from "./themeColors";

export type Side = "dark" | "light";
export type IconStyle = "classic" | "line";

export const THEME_FORMAT = 1;
/** Longer files are not read at all. */
export const LONGEST_FILE = 32 * 1024;
export const LONGEST_NAME = 40;
export const LONGEST_AUTHOR = 60;
/** Also the name of its file, so nothing that could be a path. */
const ID = /^[a-z0-9][a-z0-9-]{0,39}$/;

export interface Theme {
  id: string;
  name: string;
  author: string | null;
  /** What is not in the theme comes from here. */
  base: Side;
  icons: IconStyle;
  /** The main colors. The missing ones are those of `base`. */
  colors: Partial<Record<ColorName | "glow", string>>;
  /** Single things, over what comes from the main colors. */
  details: Partial<Record<DetailName, string>>;
}

/** Why a file is not a theme for us (the words: dialogs/userThemes.ts). */
export type Refusal = "notATheme" | "newer" | "incomplete" | "tooBig";

export interface ReadTheme {
  /** null: it cannot be used. */
  theme: Theme | null;
  /** Set when there is no theme. */
  refusal: Refusal | null;
  /** Colors that were wrong and are not in the theme. */
  leftOut: number;
  /** English, for the log. */
  problems: string[];
}

type Json = Record<string, unknown>;

const isObject = (value: unknown): value is Json => typeof value === "object" && value !== null && !Array.isArray(value);
/** Never what an object has by itself (`constructor`, `__proto__`). */
const own = (object: Json, key: string): unknown => (Object.hasOwn(object, key) ? object[key] : undefined);

/** One line without invisible characters (they could turn the text around). */
function shortText(value: unknown, longest: number): string | null {
  if (typeof value !== "string") return null;
  const text = value
    .slice(0, longest * 4)
    .replace(/[\p{C}\p{Zl}\p{Zp}\s]+/gu, " ")
    .trim();
  return text ? [...text].slice(0, longest).join("").trimEnd() : null;
}

function readColors<Name extends string>(
  value: unknown,
  names: Iterable<Name>,
  valid: (text: string) => boolean,
  problem: (text: string) => void,
): Partial<Record<Name, string>> {
  const colors: Partial<Record<Name, string>> = {};
  if (!isObject(value)) return colors;
  for (const name of names) {
    const color = own(value, name);
    if (color === undefined) continue;
    if (typeof color === "string" && valid(color)) colors[name] = color.toLowerCase();
    else problem(`the color "${name}" is not a hex color and is left out`);
  }
  return colors;
}

/** Reads a theme that was JSON. */
export function readTheme(value: unknown): ReadTheme {
  const problems: string[] = [];
  const no = (refusal: Refusal, why: string): ReadTheme => ({ theme: null, refusal, leftOut: 0, problems: [...problems, why] });
  if (!isObject(value)) return no("notATheme", "it is not a JSON object");
  const format = own(value, "format");
  if (format !== THEME_FORMAT) {
    if (typeof format === "number" && format > THEME_FORMAT) return no("newer", "it was made for a newer SaveState");
    return no("notATheme", `"format" is not ${THEME_FORMAT}`);
  }
  const id = own(value, "id");
  if (typeof id !== "string" || !ID.test(id)) return no("incomplete", `"id" is missing or is not made of a-z, 0-9 and "-" (40 at most)`);
  const name = shortText(own(value, "name"), LONGEST_NAME);
  if (!name) return no("incomplete", `"name" is missing`);
  const base = own(value, "base");
  if (base !== "dark" && base !== "light") return no("incomplete", `"base" is not "dark" or "light"`);
  const icons = own(value, "icons");
  if (icons !== undefined && icons !== "classic" && icons !== "line") problems.push(`"icons" is not "classic" or "line": the classic ones are used`);
  let leftOut = 0;
  const problem = (text: string) => {
    leftOut += 1;
    problems.push(text);
  };
  return {
    refusal: null,
    theme: {
      id,
      name,
      author: shortText(own(value, "author"), LONGEST_AUTHOR),
      base,
      icons: icons === "line" ? "line" : "classic",
      colors: readColors(own(value, "colors"), [...(Object.keys(BASE_COLORS.dark) as ColorName[]), "glow"], (text) => HEX.test(text), problem),
      details: readColors(own(value, "details"), DETAILS, (text) => HEX.test(text) || HEX_ALPHA.test(text), problem),
    },
    // After the colors were read.
    leftOut,
    problems,
  };
}

/** Reads the text of a theme file. */
export function readThemeText(text: string): ReadTheme {
  if (text.length > LONGEST_FILE) return { theme: null, refusal: "tooBig", leftOut: 0, problems: [`it is longer than ${LONGEST_FILE / 1024} KB`] };
  try {
    return readTheme(JSON.parse(text));
  } catch {
    return { theme: null, refusal: "notATheme", leftOut: 0, problems: ["it is not valid JSON"] };
  }
}
