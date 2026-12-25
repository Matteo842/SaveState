import { describe, expect, it } from "vitest";
import oled from "../themes/oled.json";
import { LONGEST_FILE, readTheme, readThemeText } from "./themeFile";

const GOOD = { format: 1, id: "night", name: "Night", base: "dark" };

describe("a theme file", () => {
  it("needs only a format, an id, a name and a base", () => {
    expect(readTheme(GOOD)).toEqual({
      theme: { id: "night", name: "Night", author: null, base: "dark", icons: "classic", colors: {}, details: {} },
      refusal: null,
      leftOut: 0,
      problems: [],
    });
  });

  it("of ours has nothing wrong in it", () => {
    expect(readTheme(oled).problems).toEqual([]);
    expect(readTheme(oled).theme!.details).toEqual(oled.details);
    expect(readTheme(oled).theme!.colors).toEqual(oled.colors);
  });

  it("is refused when it is not one", () => {
    const wrong: unknown[] = [
      null,
      [],
      "dark",
      7,
      {},
      { ...GOOD, format: "1" },
      { ...GOOD, format: 0 },
      { ...GOOD, name: "  " },
      { ...GOOD, name: ["Night"] },
      { ...GOOD, base: "blue" },
      ...["", "Night", "../night", "a/b", "a\\b", "con.json", "-a", "a b", "a".repeat(41), "è"].map((id) => ({ ...GOOD, id })),
    ];
    for (const value of wrong) {
      expect(readTheme(value).theme, JSON.stringify(value)).toBeNull();
      expect(readTheme(value).problems).toHaveLength(1);
    }
    expect(readTheme({ ...GOOD, format: 2 }).problems).toEqual(["it was made for a newer SaveState"]);
  });

  it("gives hex colors and nothing else", () => {
    const hostile = [
      "red",
      "url(https://example.com/a.png)",
      "#fff;background:url(//example.com)",
      "#fff}",
      "#ggg",
      "#12345",
      "# fff",
      "#fff\n",
      "var(--text)",
      "</style><script>alert(1)</script>",
      "rgba(0,0,0,.5)",
      "",
      0xffffff,
      null,
      { toString: () => "#ffffff" },
      ["#ffffff"],
    ];
    for (const color of hostile) {
      const { theme, problems } = readTheme({ ...GOOD, colors: { text: color, accent: "#ABC" }, details: { "save-bg": color } });
      expect(theme!.colors, String(color)).toEqual({ accent: "#abc" });
      expect(theme!.details).toEqual({});
      expect(problems).toHaveLength(2);
    }
  });

  it("lets only a detail be seen through", () => {
    const { theme } = readTheme({ ...GOOD, colors: { text: "#ffffff80" }, details: { "dialog-backdrop": "#00000080" } });
    expect(theme!.colors).toEqual({});
    expect(theme!.details).toEqual({ "dialog-backdrop": "#00000080" });
  });

  it("ignores the keys it does not know, also the dangerous ones", () => {
    const text = `{"format":1,"id":"night","name":"Night","base":"dark","css":"*{}","future":[1],
      "__proto__":{"icons":"line"},"colors":{"__proto__":{"text":"#fff"},"constructor":"#fff","glowing":"#fff"},
      "details":{"--text":"#fff","glow":"#fff","font-family":"#fff"}}`;
    const { theme, problems } = readThemeText(text);
    expect(theme).toEqual(readTheme(GOOD).theme);
    expect(problems).toEqual([]);
    expect(({} as { icons?: string }).icons).toBeUndefined();
  });

  it("has short names on one line", () => {
    const { theme } = readTheme({ ...GOOD, name: `A\u202e\n\u200bB${"c".repeat(9999)}`, author: "x".repeat(999) });
    expect(theme!.name).toBe(`A B${"c".repeat(37)}`);
    expect(theme!.author).toHaveLength(60);
  });

  it("keeps the classic icons when it asks for others", () => {
    const { theme, problems } = readTheme({ ...GOOD, icons: "https://example.com/icons" });
    expect(theme!.icons).toBe("classic");
    expect(problems).toHaveLength(1);
  });

  it("is not read when it is too long or broken", () => {
    expect(readThemeText(JSON.stringify({ ...GOOD, more: "x".repeat(LONGEST_FILE) })).theme).toBeNull();
    expect(readThemeText("{").problems).toEqual(["it is not valid JSON"]);
    expect(readThemeText(JSON.stringify(GOOD)).theme!.id).toBe("night");
  });
});
