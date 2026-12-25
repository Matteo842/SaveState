// userThemes.ts — what can be done with the themes of the user, without a
// window: the text of a file, free names, whether two themes are the same,
// what to do with a file being imported. The steps with the questions are in
// dialogs/userThemes.ts, the list in theme.ts.

import { HEX, fullHex } from "./colors";
import { BASE_COLORS, ownColors } from "./themeColors";
import { LONGEST_NAME, readThemeText, type Refusal, type Theme, THEME_FORMAT } from "./themeFile";

/** Names Windows keeps for its devices, also with `.json` after them. */
const DEVICE = /^(con|prn|aux|nul|com\d|lpt\d)$/;
const LONGEST_ID = 40;

/** The file of a theme: readable, in the order of the guide. */
export function themeText(theme: Theme): string {
  const { id, name, author, base, icons, colors, details } = theme;
  const file = {
    format: THEME_FORMAT,
    id,
    name,
    ...(author && { author }),
    base,
    icons,
    colors,
    ...(Object.keys(details).length > 0 && { details }),
  };
  return `${JSON.stringify(file, null, 2)}\n`;
}

/** As it is exported. Dark and Light say their colors: whoever opens the
 *  file has something to change. */
export function toExport(theme: Theme): Theme {
  const plain = theme.id === "dark" || theme.id === "light";
  return plain ? { ...theme, colors: { ...BASE_COLORS[theme.base] } } : theme;
}

/** The name proposed for the file. */
export function fileNameOf(name: string): string {
  const clean = name.replace(/[<>:"/\\|?*]+/g, " ").replace(/\s+/g, " ").replace(/^[. ]+|[. ]+$/g, "");
  return `${!clean || DEVICE.test(clean.toLowerCase()) ? "theme" : clean}.json`;
}

/** What a theme is, without its id: colors as they are seen, in one order. */
function essence(theme: Theme): string {
  const { name, author, base, icons, colors, details } = theme;
  const inOrder = (some: Record<string, string>) => Object.entries(some).map(([key, color]) => [key, fullHex(color)]).sort();
  return JSON.stringify([name, author, base, icons, inOrder(ownColors(theme)), colors.glow && fullHex(colors.glow), inOrder(details)]);
}

export const isSameTheme = (one: Theme, other: Theme): boolean => essence(one) === essence(other);

/** `wanted`, or the same with a number. `taken`: the ids there are, also
 *  those of files that cannot be read. */
export function freeId(wanted: string, taken: ReadonlySet<string>): string {
  const plain = wanted
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, LONGEST_ID);
  const id = plain || "theme";
  if (!taken.has(id) && !DEVICE.test(id)) return id;
  for (let number = 2; ; number += 1) {
    const next = `${id.slice(0, LONGEST_ID - `-${number}`.length)}-${number}`;
    if (!taken.has(next)) return next;
  }
}

/** `Night`, or `Night (2)` when there is one. */
export function freeName(wanted: string, names: readonly string[]): string {
  if (!names.includes(wanted)) return wanted;
  for (let number = 2; ; number += 1) {
    const end = ` (${number})`;
    const next = [...wanted].slice(0, LONGEST_NAME - end.length).join("") + end;
    if (!names.includes(next)) return next;
  }
}

/** What to do with a file. */
export type ImportPlan =
  | { kind: "refused"; why: Refusal }
  /** It is already there, the same. */
  | { kind: "there"; theme: Theme }
  /** To be written as it is here: with a free id and a free name. */
  | { kind: "new"; theme: Theme }
  /** The user has another version of it. */
  | { kind: "sameId"; theme: Theme; mine: Theme; both: Theme };

/** `ours` and `ofUser`: the themes there are; `taken`: see `freeId`. */
export function planImport(
  text: string,
  ours: readonly Theme[],
  ofUser: readonly Theme[],
  taken: ReadonlySet<string>,
): { plan: ImportPlan; leftOut: number; problems: string[] } {
  const { theme, refusal, leftOut, problems } = readThemeText(text);
  const answer = (plan: ImportPlan) => ({ plan, leftOut, problems });
  if (!theme) return answer({ kind: "refused", why: refusal ?? "notATheme" });
  const everyone = [...ours, ...ofUser];
  const same = everyone.find((one) => isSameTheme(one, theme));
  if (same) return answer({ kind: "there", theme: same });
  const another = {
    ...theme,
    id: freeId(theme.id, taken),
    name: freeName(theme.name, everyone.map(({ name }) => name)),
  };
  const mine = ofUser.find(({ id }) => id === theme.id);
  return answer(mine ? { kind: "sameId", theme, mine, both: another } : { kind: "new", theme: another });
}

/** What was typed in a color field, as `#rrggbb`; null when it is not one. */
export function typedColor(text: string): string | null {
  const hex = `#${text.trim().replace(/^#/, "")}`.toLowerCase();
  return HEX.test(hex) ? fullHex(hex) : null;
}
