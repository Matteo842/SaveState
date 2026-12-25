// @vitest-environment happy-dom
// Which drawing each theme shows, in every icon of the program.

import { act, createElement, type ReactElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DARK, LIGHT, showTheme, THEMES } from "../common/theme";
import { LINES } from "./lineIcons";
import { Icon, type IconName, ICONS, IconStyleContext, LINE_OF, ManageBackupsIcon, TrashIcon } from "./svg_icons";

const OLED = THEMES.find(({ id }) => id === "oled")!;
const names = Object.keys(ICONS) as IconName[];
let root: Root;
const show = (element: ReactElement) => act(async () => root.render(element));
const count = (what: string) => document.querySelectorAll(`#root ${what}`).length;
const everyIcon = () => createElement("div", null, ...names.map((name) => createElement(Icon, { key: name, name, size: 16 })));

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(document.querySelector("#root")!);
});
afterEach(async () => {
  await act(async () => root.unmount());
  showTheme(DARK);
  vi.unstubAllGlobals();
});

describe("the icons", () => {
  it("are the files of 3.x in Dark and Light", async () => {
    for (const theme of [DARK, LIGHT]) {
      showTheme(theme);
      await show(everyIcon());
      expect([count("img"), count("svg")], theme.id).toEqual([names.length, 0]);
    }
  });

  it("become lines when the theme changes, without drawing the page again", async () => {
    await show(everyIcon());
    await act(async () => showTheme(OLED));
    const logos = names.filter((name) => !LINE_OF[name]).length;
    expect([count("img"), count("svg")]).toEqual([logos, names.length - logos]);
    await act(async () => showTheme(DARK));
    expect(count("svg")).toBe(0);
  });

  it("follow the theme of a preview, not the one of the window", async () => {
    showTheme(OLED);
    await show(createElement(IconStyleContext, { value: "classic" }, everyIcon()));
    expect(count("svg")).toBe(0);
  });

  it("have a drawing each, in one language: 20 x 20, stroke 1.5", async () => {
    showTheme(OLED);
    await show(createElement("div", null, everyIcon(), createElement(ManageBackupsIcon, { size: 16 }), createElement(TrashIcon, { size: 16 })));
    for (const drawing of document.querySelectorAll("#root svg")) {
      // The small ones are the same grid without its empty edge.
      expect(drawing.getAttribute("viewBox")).toMatch(/^(0 0 20 20|2 2 16 16)$/);
      expect(drawing.getAttribute("stroke-width")).toBe("1.5");
      expect(drawing.childElementCount).toBeGreaterThan(0);
    }
    for (const line of Object.values(LINE_OF)) if (line) expect(LINES).toHaveProperty(line.line);
  });
});
