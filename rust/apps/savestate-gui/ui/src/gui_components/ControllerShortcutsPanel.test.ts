import { expect, test } from "vitest";
import type { ControllerShortcut } from "../api/types";
import { sameButtons } from "./ControllerShortcutsPanel";

const shortcut = (...buttons: string[]): ControllerShortcut => ({ buttons, action: "backup", targetProfile: "", inBackground: false, extra: {} });

test("differs_from_3x_two_shortcuts_with_the_same_buttons_say_so", () => {
  // In 3.x the second one never worked, and nothing told why.
  const all = [shortcut("A", "LB"), shortcut("X"), shortcut("LB", "A"), shortcut(), shortcut()];
  expect(all.map((_, index) => sameButtons(all, index))).toEqual([null, null, 1, null, null]);
});
