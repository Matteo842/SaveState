// themeReading.ts — can the words of a theme be read? Most colors are made
// readable by the rules (themeColors.ts); only the ones a theme gives as they
// are can go wrong: its two texts on its four backgrounds, and the buttons.

import { contrast, over } from "./colors";
import { BASE_COLORS, byRule, type ColorName, MAIN_VARIABLES, type RULES, variablesOf } from "./themeColors";
import type { Theme } from "./themeFile";

/** Under these the editor says it. Dark, as in 3.x, has a quiet text of 4.2. */
const CLEAR = { text: 4, mutedText: 3 } as const;
/** Under this a text is nearly invisible. */
const LOST = 2.5;
/** Under this two colors look the same. */
const SAME = 1.15;

type Look = Pick<Theme, "base" | "colors" | "details">;

/** A main color as it is really seen: a detail can change it. */
function seen(theme: Look) {
  const variables = variablesOf(theme);
  return (name: ColorName) => variables[`--${MAIN_VARIABLES[name]}`] ?? BASE_COLORS[theme.base][name];
}

/** How well a color reads, also when it is seen through. */
const reads = (front: string, back: string) => contrast(over(front, back), back);

/** The texts of the window cannot be read: the user needs a way back that
 *  does not depend on this theme (ThemeNotice.tsx, Dialog.tsx). */
export function isUnreadable(theme: Look): boolean {
  const color = seen(theme);
  return (["window", "surface", "field", "button"] as const).some((back) => reads(color("text"), color(back)) < LOST);
}

export interface Unclear {
  /** For a text: the backgrounds it cannot be read on. For a background: the
   *  texts that cannot be read there. */
  with: Partial<Record<ColorName, ColorName[]>>;
  /** The buttons have the color of the window, and so do their borders. */
  lostButtons: boolean;
  /** A text that a detail makes hard to read. */
  details: boolean;
}

/** What a detail can spoil, both colors by name. */
const PAIRS: [keyof typeof RULES, keyof typeof RULES][] = [
  ["save-text", "save-bg"],
  ["danger-text", "danger-bg"],
  ["cancel-text", "cancel-bg"],
  ["menu-text", "menu-bg"],
  ["menu-hover-text", "menu-hover-bg"],
  ["titlebar-text", "titlebar-bg"],
  ["row-selected-text", "row-selected-bg"],
  ["backup-text", "action-bg"],
  ["restore-text", "action-bg"],
  ["manage-text", "action-bg"],
  ["badge-good-text", "badge-good-bg"],
];

export function unclear(theme: Look): Unclear {
  const color = seen(theme);
  const pairs: Unclear["with"] = {};
  for (const [front, backs] of [
    ["text", ["window", "surface", "field", "button"]],
    ["mutedText", ["window", "surface", "field"]],
  ] as const) {
    for (const back of backs) {
      if (reads(color(front), color(back)) >= CLEAR[front]) continue;
      (pairs[front] ??= []).push(back);
      (pairs[back] ??= []).push(front);
    }
  }
  const variables = variablesOf(theme);
  return {
    with: pairs,
    lostButtons: reads(color("border"), color("window")) < SAME && reads(color("button"), color("window")) < SAME,
    details: PAIRS.some(([front, back]) => {
      if (!(front in theme.details) && !(back in theme.details)) return false;
      const [a, b] = [front, back].map((name) => variables[`--${name}`] ?? byRule(name, theme));
      return reads(a!, b!) < CLEAR.mutedText;
    }),
  };
}
