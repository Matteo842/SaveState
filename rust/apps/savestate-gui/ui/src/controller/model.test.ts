import { expect, test } from "vitest";
import { newCapture, nextCapture } from "./capture";
import { badgeText, DEFAULT_MAPPINGS, nextIn, PAD_ACTIONS, PAD_BUTTONS, type Rect, SHORTCUT_ACTIONS } from "./model";

const box = (left: number, top: number, width = 50, height = 20): Rect => ({ left, top, right: left + width, bottom: top + height });

test("a move goes to the nearest one of the same column", () => {
  const from = box(100, 100);
  const others = [box(100, 160), box(260, 130), box(100, 40), box(0, 100), box(300, 100)];
  expect(nextIn("down", from, others)).toBe(0);
  expect(nextIn("up", from, others)).toBe(2);
  expect(nextIn("left", from, others)).toBe(3);
  expect(nextIn("right", from, others)).toBe(4);
});

test("a row with one button at its end is not skipped", () => {
  // The tabs of the controller panel, "+" and "Reset defaults".
  expect(nextIn("down", box(224, 123, 138, 42), [box(827, 175, 42, 36), box(31, 660, 107, 38)])).toBe(0);
});

test("up and down also reach something aside, left and right do not", () => {
  const from = box(0, 0);
  expect(nextIn("down", from, [box(400, 100)])).toBe(0);
  expect(nextIn("right", from, [box(400, 100)])).toBe(-1);
  expect(nextIn("up", from, [box(400, 100)])).toBe(-1);
});

test("every button has a known first action and a short name", () => {
  const actions = PAD_ACTIONS.map((one) => one.value);
  for (const button of PAD_BUTTONS) {
    expect(actions).toContain(DEFAULT_MAPPINGS[button]);
    expect(badgeText(button).length).toBeLessThanOrEqual(2);
  }
  for (const action of SHORTCUT_ACTIONS) expect(actions).toContain(action);
  expect(badgeText("Start")).toBe("St");
  expect(badgeText("D-Up")).toBe("↑");
});

test("differs_from_3x_a_shortcut_is_chosen_by_pressing_it", () => {
  // 3.x asked for one button at a time, in three slots.
  const steps = [["A"], [], ["LB"], ["LB", "Y"], ["Y"], []];
  let capture = newCapture(true);
  const seen = steps.map((down) => (capture = nextCapture(capture, down)).buttons.join("+"));
  // The A that opened the capture is not part of it.
  expect(seen).toEqual(["", "", "LB", "LB+Y", "LB+Y", "LB+Y"]);
  expect(capture.done).toBe(true);
});

test("four buttons start the choice again after a release", () => {
  let capture = nextCapture(newCapture(false), ["A", "B", "X", "Y"]);
  expect(capture).toEqual(newCapture(true));
  capture = nextCapture(capture, ["A"]);
  capture = nextCapture(capture, []);
  expect(capture.done).toBe(false);
  capture = nextCapture(nextCapture(capture, ["B"]), []);
  expect(capture).toMatchObject({ buttons: ["B"], done: true });
});

test("differs_from_3x_a_button_inside_another_control_is_to_its_right", () => {
  // The arrow of "Game process": in 3.x only the mouse opened that list.
  const field = { left: 0, top: 0, right: 200, bottom: 28 };
  const arrow = { left: 179, top: 1, right: 199, bottom: 27 };
  const next = { left: 220, top: 0, right: 420, bottom: 28 };
  expect(nextIn("right", field, [next, arrow])).toBe(1);
  expect(nextIn("right", arrow, [field, next])).toBe(1);
  expect(nextIn("left", arrow, [field, next])).toBe(0);
  expect(nextIn("left", next, [arrow, field])).toBe(1);
});
