// @vitest-environment happy-dom
// What the editor says next to a color, and when a theme needs a way back.

import { expect, it } from "vitest";
import { THEMES } from "./theme";
import type { Theme } from "./themeFile";
import { isUnreadable, unclear } from "./themeReading";

const dark = (colors: Theme["colors"], details: Theme["details"] = {}) => ({ base: "dark" as const, colors, details });

it("our themes have nothing to say", () => {
  for (const theme of THEMES) {
    expect(unclear(theme), theme.id).toEqual({ with: {}, lostButtons: false, details: false });
    expect(isUnreadable(theme), theme.id).toBe(false);
  }
});

it("a text and its background are both told", () => {
  // Good on the window, not on a light list.
  expect(unclear(dark({ field: "#d0d0d0" })).with).toEqual({ field: ["text", "mutedText"], text: ["field"], mutedText: ["field"] });
  expect(unclear(dark({ mutedText: "#555555" })).with.mutedText).toEqual(["window", "surface", "field"]);
});

it("colors the program makes readable by itself are never told", () => {
  const same = { info: "#2d2d2d", ok: "#2d2d2d", warning: "#2d2d2d", danger: "#2d2d2d", accent: "#2d2d2d", bar: "#f0f0f0", line: "#2d2d2d" };
  expect(unclear(dark(same))).toEqual({ with: {}, lostButtons: false, details: false });
});

it("buttons are lost only without a color and without a border", () => {
  expect(unclear(dark({ button: "#2d2d2d" })).lostButtons).toBe(false);
  expect(unclear(dark({ button: "#2d2d2d", border: "#2e2e2e" })).lostButtons).toBe(true);
});

it("what is seen counts: a detail over a main color, and what shows through", () => {
  expect(unclear(dark({ field: "#d0d0d0" }, { "input-bg": "#3c3c3c" })).with).toEqual({});
  expect(unclear(dark({}, { text: "#ffffff10" })).with.text).toEqual(["window", "surface", "field", "button"]);
  expect(isUnreadable(dark({}, { text: "#ffffff10" }))).toBe(true);
  expect(unclear(dark({}, { "save-text": "#2a7a48" })).details).toBe(true);
  expect(unclear(dark({}, { "row-line": "#ffffff" })).details).toBe(false);
});

it("only a text nearly gone asks for the way back", () => {
  expect(isUnreadable(dark({ text: "#8a8a8a" }))).toBe(false);
  expect(isUnreadable(dark({ text: "#555555" }))).toBe(true);
  expect(isUnreadable(dark({ surface: "#eeeeee" }))).toBe(true);
});
