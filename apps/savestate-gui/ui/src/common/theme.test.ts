// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLogWriter } from "./log";
import { choiceOf, DARK, dropUserTheme, findTheme, isOfUser, LIGHT, putUserTheme, setUserThemes, showTheme, takenIds, themeOf, THEMES, userThemes } from "./theme";

const OLED = THEMES.find(({ id }) => id === "oled")!;
const page = document.documentElement;
const log = vi.fn();

beforeEach(() => setLogWriter(log));
afterEach(() => {
  showTheme(DARK);
  log.mockClear();
});

describe("the themes there are", () => {
  it("are Dark, Light and OLED, each with its own name", () => {
    expect(THEMES.map(({ id }) => id)).toEqual(["dark", "light", "oled"]);
  });
});

describe("the saved choice", () => {
  const saved = (theme: string, themeDark = "oled", themeLight = "light") => themeOf(choiceOf({ theme, themeDark, themeLight }));

  it("has a theme for each side", () => {
    expect(saved("dark")).toBe(OLED);
    expect(saved("light")).toBe(LIGHT);
    expect(saved("dark", "dark")).toBe(DARK);
  });

  it("is dark when the side is a strange one, as in 3.x", () => {
    expect(saved("blue", "dark")).toBe(DARK);
  });

  it("falls back to the plain theme of the side, and says it once", () => {
    expect(saved("dark", "gone")).toBe(DARK);
    expect(saved("dark", "gone")).toBe(DARK);
    expect(log.mock.calls).toEqual([["warning", 'The theme "gone" is not among the dark ones: dark is used']]);
  });

  it("writes a strange name in the log as one short line", () => {
    expect(saved("dark", `../${"x\n".repeat(99)}`)).toBe(DARK);
    expect(log.mock.lastCall![1]).toMatch(/^The theme "\.\.\/(x\\n)+x" is not among the dark ones: dark is used$/);
    expect(log.mock.lastCall![1].length).toBeLessThan(200);
  });

  it("never puts a dark theme on the light side", () => {
    expect(findTheme("oled", "light")).toBe(LIGHT);
  });
});

describe("the themes of the user", () => {
  const file = (id: string, change: object = {}) => ({
    id,
    text: JSON.stringify({ format: 1, id, name: id.toUpperCase(), base: "dark", colors: { window: "#112233" }, ...change }),
  });
  const names = () => userThemes().map(({ id }) => id);
  afterEach(() => setUserThemes([]));

  it("are the good files, by name; each of the others leaves one line in the log", () => {
    setUserThemes([
      file("b"),
      file("a"),
      { id: "locked", text: null },
      { id: "photo", text: "{ not json" },
      { id: "empty", text: "" },
      { id: "list", text: "[1, 2]" },
      file("future", { format: 9 }),
      file("nameless", { name: "" }),
      file("partly", { colors: { window: "red", text: "#ffffff" } }),
    ]);
    expect(names()).toEqual(["a", "b", "partly"]);
    // "locked": Rust has already written why.
    expect(log.mock.calls.map(([, text]) => text)).toEqual([
      "The theme file photo.json is not used: it is not valid JSON",
      "The theme file empty.json is not used: it is not valid JSON",
      "The theme file list.json is not used: it is not a JSON object",
      "The theme file future.json is not used: it was made for a newer SaveState",
      'The theme file nameless.json is not used: "name" is missing',
      'The theme file partly.json is used, but the color "window" is not a hex color and is left out',
    ]);
  });

  it("go by the name of their file, and never in place of ours", () => {
    setUserThemes([file("copy", { id: "original" }), file("oled")]);
    expect(names()).toEqual(["copy"]);
    expect(findTheme("oled", "dark")).toBe(OLED);
    expect(log).toHaveBeenCalledTimes(1);
  });

  it("can be chosen; one that is gone is the plain one of its side", () => {
    setUserThemes([file("mine")]);
    const saved = () => themeOf(choiceOf({ theme: "dark", themeDark: "mine", themeLight: "light" }));
    expect([saved().id, isOfUser(saved())]).toEqual(["mine", true]);
    dropUserTheme("mine");
    expect(saved()).toBe(DARK);
  });

  it("keep their names, also of the files that cannot be used", () => {
    setUserThemes([{ id: "locked", text: null }]);
    putUserTheme({ ...DARK, id: "new", name: "New" });
    putUserTheme({ ...DARK, id: "new", name: "Newer" });
    expect(userThemes().map(({ name }) => name)).toEqual(["Newer"]);
    expect([...takenIds()].sort()).toEqual(["dark", "light", "locked", "new", "oled"]);
  });
});

describe("a theme on the page", () => {
  it("leaves nothing over Dark and Light: only themes.css draws them", () => {
    for (const theme of [DARK, LIGHT]) {
      showTheme(OLED);
      showTheme(theme);
      expect(page.style.length).toBe(0);
      expect({ ...page.dataset }).toEqual({ theme: theme.id, icons: "classic" });
    }
  });

  it("puts its variables over those of its base", () => {
    showTheme(OLED);
    expect(page.dataset).toMatchObject({ theme: "dark", icons: "line" });
    expect(page.hasAttribute("data-glow")).toBe(true);
    expect(page.style.getPropertyValue("--widget-bg")).toBe("#000000");
    expect(page.style.getPropertyValue("--save-bg")).toBe(OLED.details["save-bg"]);
  });
});
