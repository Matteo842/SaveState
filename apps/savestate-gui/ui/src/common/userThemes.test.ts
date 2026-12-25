// @vitest-environment happy-dom
// The files of the themes: written, read back, and what to do with one that
// comes from somebody else.

import { describe, expect, it } from "vitest";
import { THEMES } from "./theme";
import { BASE_COLORS, variablesOf } from "./themeColors";
import { LONGEST_FILE, readThemeText, type Theme } from "./themeFile";
import { fileNameOf, freeId, freeName, isSameTheme, planImport, themeText, toExport, typedColor } from "./userThemes";

const MINE: Theme = {
  id: "mint",
  name: "Mint",
  author: "Lea",
  base: "light",
  icons: "line",
  colors: { window: "#e4f3ec", accent: "#0f766e", glow: "#00ffaa" },
  details: { "row-line": "#11223344" },
};
const TAKEN = new Set(["dark", "light", "oled", "mint"]);
const plan = (text: string, ofUser: Theme[] = [MINE]) => planImport(text, THEMES, ofUser, new Set([...TAKEN, ...ofUser.map(({ id }) => id)]));

describe("a file", () => {
  it("gives back the same theme", () => {
    expect(readThemeText(themeText(MINE))).toEqual({ theme: MINE, refusal: null, leftOut: 0, problems: [] });
  });

  it("is written to be read by a person", () => {
    expect(themeText({ ...MINE, author: null, details: {} }).split("\n").slice(0, 7)).toEqual([
      "{",
      '  "format": 1,',
      '  "id": "mint",',
      '  "name": "Mint",',
      '  "base": "light",',
      '  "icons": "line",',
      '  "colors": {',
    ]);
  });

  it("of Dark and Light says all their main colors, and is still Dark and Light", () => {
    for (const theme of THEMES) {
      const { theme: back, problems } = readThemeText(themeText(toExport(theme)));
      expect(problems).toEqual([]);
      expect(back!.colors).toMatchObject(theme.id === "oled" ? theme.colors : BASE_COLORS[theme.base]);
      expect(variablesOf(back!), theme.id).toEqual(variablesOf(theme));
      expect(plan(themeText(toExport(theme))).plan).toEqual({ kind: "there", theme });
    }
  });

  it("has a name every system accepts", () => {
    expect(["Deep forest", "a/b\\c: d?", "..", "CON", "夜", " .x. "].map(fileNameOf)).toEqual([
      "Deep forest.json",
      "a b c d.json",
      "theme.json",
      "theme.json",
      "夜.json",
      "x.json",
    ]);
  });
});

describe("two themes", () => {
  it("are the same when they look the same and have the same name", () => {
    const { window: _, ...others } = MINE.colors;
    expect(isSameTheme(MINE, { ...MINE, id: "other" })).toBe(true);
    expect(isSameTheme(MINE, { ...MINE, colors: { ...others, window: MINE.colors.window, bar: "#FFF".toLowerCase() } })).toBe(true);
    for (const change of [{ name: "x" }, { author: null }, { base: "dark" }, { icons: "classic" }, { colors: others }, { details: {} }] as Partial<Theme>[]) {
      expect(isSameTheme(MINE, { ...MINE, ...change }), JSON.stringify(change)).toBe(false);
    }
  });

  it("never have the same name or the same file", () => {
    expect(["Città d'inverno", "夜", "???", "mint", "Mint", "con", "a".repeat(60)].map((name) => freeId(name, TAKEN))).toEqual([
      "citta-d-inverno",
      "theme",
      "theme",
      "mint-2",
      "mint-2",
      "con-2",
      "a".repeat(40),
    ]);
    expect(freeId("a".repeat(60), new Set(["a".repeat(40)]))).toBe(`${"a".repeat(38)}-2`);
    expect([freeName("Mint", []), freeName("Mint", ["Mint", "Mint (2)"])]).toEqual(["Mint", "Mint (3)"]);
    expect(freeName("x".repeat(40), ["x".repeat(40)])).toBe(`${"x".repeat(36)} (2)`);
  });
});

describe("a file from somebody else", () => {
  const text = (change: object) => JSON.stringify({ ...(JSON.parse(themeText(MINE)) as object), ...change });

  it("is new", () => {
    expect(plan(themeText(MINE), [])).toEqual({ plan: { kind: "new", theme: { ...MINE, id: "mint-2" } }, leftOut: 0, problems: [] });
    expect(plan(text({ id: "sea", name: "Sea" })).plan).toMatchObject({ kind: "new", theme: { id: "sea", name: "Sea" } });
  });

  it("is already there", () => {
    expect(plan(themeText(MINE)).plan).toEqual({ kind: "there", theme: MINE });
  });

  it("is another version of one of the user", () => {
    const { plan: found } = plan(text({ author: "Tom" }));
    expect(found).toMatchObject({ kind: "sameId", mine: MINE, theme: { id: "mint", author: "Tom" }, both: { id: "mint-2", name: "Mint (2)" } });
  });

  it("never takes the place of ours, nor its name", () => {
    expect(plan(text({ id: "oled", name: "OLED" })).plan).toMatchObject({ kind: "new", theme: { id: "oled-2", name: "OLED (2)" } });
  });

  it("is good without the colors that are wrong", () => {
    const colors = { window: "red", bar: "url(https://example.org/x)", line: "#123;}", accent: "#0f766e", unknown: "#ffffff" };
    const { plan: found, leftOut } = plan(text({ id: "sea", name: "Sea", colors }));
    expect([found.kind, leftOut]).toEqual(["new", 3]);
    expect(found.kind === "new" && found.theme.colors).toEqual({ accent: "#0f766e" });
  });

  it("is refused when it is not a theme", () => {
    const refused = (file: string) => {
      const { plan: found, problems } = plan(file);
      expect(problems.length).toBe(1);
      return found.kind === "refused" && found.why;
    };
    for (const wrong of ["", "{", "[]", "null", "7", '"x"', "{}", '{"format": "1"}', "\u0000", "<html>"]) expect(refused(wrong), wrong).toBe("notATheme");
    expect(refused(text({ format: 2 }))).toBe("newer");
    for (const missing of [{ id: 7 }, { id: "../x" }, { id: "a/b" }, { name: " " }, { base: "blue" }]) expect(refused(text(missing))).toBe("incomplete");
    expect(refused(" ".repeat(LONGEST_FILE + 1))).toBe("tooBig");
  });

  it("cannot bring anything but names and colors", () => {
    const hostile = `{"format":1,"id":"sea","name":"<img src=x onerror=alert(1)>\\u202e\\n${"y".repeat(99)}","base":"dark","css":"*{display:none}",
      "__proto__":{"polluted":1},"colors":{"__proto__":{"polluted":1},"constructor":"#ffffff","window":"#000;}body{display:none"},"details":{"overlay-bg":"var(--x)","font-family":"#ffffff"}}`;
    const { plan: found } = plan(hostile);
    expect(found.kind).toBe("new");
    if (found.kind !== "new") return;
    expect([...found.theme.name].length).toBe(40);
    expect(found.theme.name).toMatch(/^<img src=x onerror=alert\(1\)> y+$/);
    expect([found.theme.colors, found.theme.details]).toEqual([{}, {}]);
    expect(Object.keys(found.theme).sort()).toEqual(["author", "base", "colors", "details", "icons", "id", "name"]);
    expect("polluted" in {}).toBe(false);
  });
});

it("a color can be typed in the ways people write it", () => {
  expect(["#1A2b3C", " 1a2b3c ", "#abc", "abc", "", "#12", "red", "#12345678", "##123456"].map(typedColor)).toEqual([
    "#1a2b3c",
    "#1a2b3c",
    "#aabbcc",
    "#aabbcc",
    null,
    null,
    null,
    null,
    null,
  ]);
});
