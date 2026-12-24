// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLogWriter } from "./log";
import { choiceOf, DARK, findTheme, LIGHT, showTheme, themeOf, THEMES } from "./theme";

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
