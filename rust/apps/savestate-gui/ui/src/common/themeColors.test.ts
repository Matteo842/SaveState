// The table that makes the colors of a theme, against themes.css; and how
// well everything reads, measured in every theme there is.

import { describe, expect, it } from "vitest";
import { brightness, contrast, HEX, hexOfHsl, hslOf, mix, over, readable, textOn } from "./colors";
import { THEMES } from "./theme";
import { BASE_COLORS, type ColorName, DETAILS, FROM_BASE, MAIN_VARIABLES, MARK_CONTRAST, RULES, TEXT_CONTRAST, variablesOf } from "./themeColors";
import type { Theme } from "./themeFile";

const files = import.meta.glob<string>("../**/*.{css,tsx}", { query: "?raw", import: "default", eager: true });
const css = files["./themes.css"]!.replace(/\/\*[\s\S]*?\*\//g, "");
/** The variables of a block of themes.css. */
function block(side: "dark" | "light"): Record<string, string> {
  const body = new RegExp(`\\[data-theme="${side}"\\]\\s*\\{([^}]*)\\}`).exec(css)![1]!;
  return Object.fromEntries([...body.matchAll(/--([\w-]+):\s*([^;]+);/g)].map(([, name, value]) => [name!, value!.trim()]));
}
const dark = block("dark");
/** Light writes only what is not the same in Dark. */
const BLOCKS = { dark, light: { ...dark, ...block("light") } };
/** The language window is dark in both, and its variables are apart. */
const LANGUAGE = Object.fromEntries([...css.matchAll(/--(lang-[\w-]+):\s*([^;]+);/g)].map(([, name, value]) => [name!, value!.trim()]));
/** All the variables of a theme, as the page has them. */
function all(theme: Pick<Theme, "base" | "colors" | "details">): Record<string, string> {
  const own = Object.entries(variablesOf(theme)).map(([name, value]) => [name.slice(2), value]);
  return { ...BLOCKS[theme.base], ...Object.fromEntries(own) };
}

describe("colors", () => {
  it("are measured as WCAG says", () => {
    expect(contrast("#000", "#ffffff")).toBeCloseTo(21);
    expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
    expect(brightness("#fff")).toBeCloseTo(1);
    expect(mix("#000000", "#ffffff", 50)).toBe("#808080");
    expect(textOn("#ffee00")).toBe("#000000");
    expect(textOn("#000")).toBe("#ffffff");
  });
  it("go to hue, strength and light and back", () => {
    for (const hex of ["#000000", "#ffffff", "#808080", "#e5242b", "#0a0b0c", "#4f46e5", "#ffa500", "#123456", "#00ff7f"]) {
      expect(hexOfHsl(hslOf(hex)), hex).toBe(hex);
    }
    expect(hslOf("#ff0000")).toEqual({ hue: 0, strength: 100, light: 50 });
  });
  it("seen through are measured over what is behind", () => {
    expect(over("#ffffff00", "#123456")).toBe("#123456");
    expect(over("#ffffffff", "#123456")).toBe("#ffffff");
    expect(over("#abcdef", "#123456")).toBe("#abcdef");
  });
  it("change only as much as they need to be read", () => {
    expect(readable("#ffffff", "#000000", 4.5)).toBe("#ffffff");
    const blue = readable("#0000ff", "#000000", 4.5);
    expect(contrast(blue, "#000000")).toBeGreaterThanOrEqual(4.5);
    expect(contrast(blue, "#000000")).toBeLessThan(5.5);
  });
});

describe("the variables of a theme", () => {
  it("are those of the base when it has no colors", () => {
    expect(variablesOf({ base: "dark", colors: {}, details: {} })).toEqual({});
  });

  it("start from the real colors of Dark and Light", () => {
    for (const side of ["dark", "light"] as const) {
      const real = Object.entries(MAIN_VARIABLES).map(([name, variable]) => [name, BLOCKS[side][variable]]);
      expect(Object.fromEntries(real), side).toEqual(BASE_COLORS[side]);
    }
  });

  it("have a rule each, and each rule a variable", () => {
    const used = Object.values(files).join("\n");
    const known = { ...dark, ...LANGUAGE };
    const names = Object.keys(known).filter((name) => /^(#|rgba?\()/.test(known[name]!) && used.includes(`--${name})`));
    expect(names.length).toBeGreaterThan(150);
    expect(names.filter((name) => !(DETAILS as readonly string[]).includes(name))).toEqual([]);
    expect(DETAILS.filter((name) => !(name in known))).toEqual([]);
    expect(Object.keys(block("light")).filter((name) => !(name in dark))).toEqual([]);
    expect(FROM_BASE.filter((name) => name in RULES)).toEqual([]);
  });

  it("do not change when the theme says a color its base already has", () => {
    for (const base of ["dark", "light"] as const) {
      expect(variablesOf({ base, colors: { ...BASE_COLORS[base] }, details: {} }), base).toEqual({});
    }
    expect(variablesOf({ base: "light", colors: { bar: "#fff" }, details: {} })).toEqual({});
  });

  it("change only where a color of the theme is used", () => {
    const changed = variablesOf({ base: "light", colors: { info: "#123456" }, details: {} });
    expect(changed["--lock-on-bg"]).toBe("#123456");
    expect(changed["--backup-text"]).toBeDefined();
    expect(["--text", "--widget-bg", "--save-bg", "--row-selected-bar"].filter((name) => name in changed)).toEqual([]);
  });

  it("are last what the theme says by name", () => {
    const theme = { base: "dark", colors: { ok: "#00ff00" }, details: { "save-bg": "#010203" } } as const;
    expect(variablesOf(theme)["--save-bg"]).toBe("#010203");
  });

  it("are always colors", () => {
    for (const theme of THEMES) {
      for (const [name, color] of Object.entries(variablesOf(theme))) {
        expect(color, name).toMatch(/^(#[0-9a-f]{3}|#[0-9a-f]{6}|#[0-9a-f]{8}|rgba\(\d+, \d+, \d+, [\d.]+\))$/);
      }
    }
  });
});

// ---- Contrast -------------------------------------------------------------

type Pair = [front: string, back: string];
/** What is read. */
const TEXTS: Pair[] = [
  ["text", "widget-bg"],
  ["text", "dialog-bg"],
  ["text", "input-bg"],
  ["text", "button-bg"],
  ["text", "button-hover-bg"],
  ["text", "menu-bg"],
  ["label", "widget-bg"],
  ["group-title", "widget-bg"],
  ["status-text", "widget-bg"],
  ["status-text", "dialog-bg"],
  ["status-text", "input-bg"],
  ["titlebar-text", "titlebar-bg"],
  ["row-selected-text", "row-selected-bg"],
  ["menu-hover-text", "menu-hover-bg"],
  ["backup-text", "action-bg"],
  ["restore-text", "action-bg"],
  ["save-text", "save-bg"],
  ["save-text", "save-hover-bg"],
  ["danger-text", "danger-bg"],
  ["danger-text", "danger-hover-bg"],
  ["cancel-text", "cancel-bg"],
  ["cloud-on", "widget-bg"],
  ["cloud-failed", "widget-bg"],
  ["cloud-warning", "widget-bg"],
  ["toast-title", "toast-bg"],
  ["toast-text", "toast-bg"],
  ["toast-app", "toast-bg"],
  ["badge-good-text", "badge-good-bg"],
  ["badge-grey-text", "badge-grey-bg"],
];
/** What is only seen: icons, and the borders of what is pressed. */
const MARKS: Pair[] = [
  ["button-border", "widget-bg"],
  ["input-border", "input-bg"],
  ["checkbox-border", "input-bg"],
  ["titlebar-glyph", "titlebar-bg"],
  ["icon-star", "input-bg"],
  ["icon-star-empty", "input-bg"],
  ["icon-lock", "input-bg"],
  ["icon-note", "input-bg"],
  ["group-mark", "widget-bg"],
  ["switch-off", "widget-bg"],
  ["switch-on", "widget-bg"],
  ["pad-focus", "widget-bg"],
];

/** Dark and Light are the colors of 3.x and stay as they are: what of theirs
 *  is under the measure is written here, so nothing else joins it. */
const AS_IN_3X: Record<string, string[]> = {
  dark: [
    "status-text on input-bg: 4.2",
    "backup-text on action-bg: 3.7",
    "save-text on save-bg: 3.7",
    "save-text on save-hover-bg: 2.9",
    "button-border on widget-bg: 2.4",
    "input-border on input-bg: 1.5",
    "checkbox-border on input-bg: 1.5",
    "icon-star-empty on input-bg: 2.7",
    "group-mark on widget-bg: 2.8",
    "switch-off on widget-bg: 2.5",
  ],
  light: [
    "danger-text on danger-bg: 3.9",
    "danger-text on danger-hover-bg: 3.3",
    "button-border on widget-bg: 1.5",
    "input-border on input-bg: 1.6",
    "checkbox-border on input-bg: 1.6",
    "switch-off on widget-bg: 2.1",
  ],
};

function low(theme: Theme): string[] {
  const colors = all(theme);
  const under = (pairs: Pair[], least: number) =>
    pairs
      .filter(([front, back]) => {
        for (const name of [front, back]) expect(colors[name], `${theme.id}: ${name}`).toMatch(HEX);
        return contrast(colors[front]!, colors[back]!) < least;
      })
      .map(([front, back]) => `${front} on ${back}: ${contrast(colors[front]!, colors[back]!).toFixed(1)}`);
  return [...under(TEXTS, TEXT_CONTRAST), ...under(MARKS, MARK_CONTRAST)];
}

describe("everything can be read", () => {
  it.each(THEMES)("in $name", (theme) => {
    expect(low(theme)).toEqual(AS_IN_3X[theme.id] ?? []);
  });

  it("and the background of OLED is really off", () => {
    const colors = all(THEMES.find(({ id }) => id === "oled")!);
    for (const name of ["widget-bg", "titlebar-bg", "statusbar-bg", "dialog-bg", "input-bg", "button-bg", "menu-bg", "toast-bg", "scroll-track"]) {
      expect(colors[name], name).toBe("#000000");
    }
  });

  it("also when somebody chooses colors at random", () => {
    // The texts whose color is worked out, not the ones a theme gives as they are.
    const safe: Pair[] = TEXTS.filter(([front]) => /^(titlebar-text|save-text|danger-text|cancel-text|cloud-|toast-title|backup-text|restore-text)/.test(front));
    let seed = 7;
    const next = () => (seed = (seed * 48271) % 2147483647);
    const names = Object.keys(BASE_COLORS.dark) as ColorName[];
    for (let round = 0; round < 300; round += 1) {
      const color = () => `#${(next() % 0x1000000).toString(16).padStart(6, "0")}`;
      const colors = Object.fromEntries(names.map((name) => [name, color()]));
      const made = all({ base: round % 2 ? "dark" : "light", colors, details: {} });
      for (const [front, back] of safe) {
        expect(contrast(made[front]!, made[back]!), `${front} on ${back} ${JSON.stringify(colors)}`).toBeGreaterThanOrEqual(TEXT_CONTRAST);
      }
    }
  });
});
