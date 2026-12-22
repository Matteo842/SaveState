// @vitest-environment happy-dom
// The focus manager on small pages made as the real ones. happy-dom places
// nothing, so each control says where it is with data-at="left top width height".

import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ControllerEvent, ControllerShortcut } from "../api/types";
import { PadFocus, type HomeActions } from "./focus";
import { openLayer } from "./layers";
import { DEFAULT_MAPPINGS } from "./model";

let pad: PadFocus;
let stop: () => void;
let closers: (() => void)[] = [];
let clock = 0;
const home = {
  move: vi.fn<HomeActions["move"]>(() => true),
  run: vi.fn<HomeActions["run"]>(),
  shortcut: vi.fn<HomeActions["shortcut"]>(),
};
/** The buttons pressed, by id. */
let clicks: string[] = [];

const HOME = `
  <div class="main-window">
    <button id="gear" data-pad-above data-at="600 0 28 28">gear</button>
    <div class="profile-table" data-pad-list data-at="0 40 700 300">
      <button class="delete-profile" id="bin" data-at="650 60 20 20"></button>
    </div>
    <fieldset class="actions-group">
      <button id="backup" class="centered-icon-button" data-pad-action="backup" data-at="0 350 200 40">Backup</button>
      <button id="restore" class="centered-icon-button" data-pad-action="restore" data-at="220 350 200 40">Restore</button>
      <button id="manage" class="centered-icon-button" data-pad-action="manage_backups" data-at="440 350 200 40" disabled>Manage</button>
    </fieldset>
    <fieldset class="general-group">
      <button id="new" class="centered-icon-button" data-pad-general="backup" data-at="0 400 200 34">New</button>
      <button id="steam" class="centered-icon-button" data-pad-general="restore" data-at="220 400 200 34">Steam</button>
      <button id="cloud" class="centered-icon-button" data-pad-general="context_menu" data-at="440 400 200 34">Cloud</button>
    </fieldset>
  </div>`;

beforeEach(() => {
  vi.useFakeTimers();
  clock = 10_000;
  vi.spyOn(performance, "now").mockImplementation(() => clock);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const at = this.dataset.at ?? this.querySelector<HTMLElement>("[data-at]")?.dataset.at;
    const [left, top, width, height] = (at ?? "0 0 0 0").split(" ").map(Number);
    return new DOMRect(left, top, width, height);
  });
  document.body.innerHTML = HOME;
  clicks = [];
  document.body.addEventListener("click", clicked);
  for (const mock of Object.values(home)) mock.mockClear();
  pad = new PadFocus();
  stop = pad.start();
  pad.setHome(home);
});

afterEach(() => {
  for (const close of closers) close();
  closers = [];
  stop();
  document.body.removeEventListener("click", clicked);
  vi.restoreAllMocks();
  vi.useRealTimers();
});

function clicked(event: Event) {
  const { id } = event.target as HTMLElement;
  if (id) clicks.push(id);
}

const settle = () => vi.advanceTimersByTime(5);
const hear = (event: ControllerEvent) => {
  pad.hear(event);
  settle();
};
function hold(...buttons: string[]) {
  hear({ type: "down", buttons });
}
/** Down, what the reader makes of it, up. */
function press(button: string) {
  hold(button);
  hear({ type: "press", button });
  hold();
}
function go(to: "up" | "down" | "left" | "right", times = 1) {
  for (let at = 0; at < times; at += 1) hear({ type: "move", to, repeat: at > 0 });
}
const wake = () => press("Y");
const focused = () => [...document.querySelectorAll<HTMLElement>("[data-pad-focus]")].map((one) => one.id);
const badges = () =>
  Object.fromEntries([...document.querySelectorAll<HTMLElement>("[data-pad-badge]")].map((one) => [one.dataset.padBadge, one.id]));

/** Draws a dialog and closes it again. */
function dialog(html: string, className = "dialog"): () => void {
  const box = document.createElement("div");
  box.className = className;
  box.innerHTML = html;
  document.body.append(box);
  const leave = openLayer(box);
  const close = () => {
    box.remove();
    leave();
    settle();
  };
  closers.push(close);
  settle();
  return close;
}

const DELETE = `
  <button class="dialog-close" id="x" data-at="300 100 20 20"></button>
  <div class="dialog-buttons">
    <button id="yes" class="save-button" data-at="100 200 80 30">Yes</button>
    <button id="no" class="default" data-pad-reject="true" data-at="200 200 80 30">No</button>
  </div>`;

/** A list that selects on mousedown, as the restore dialog. */
function listDialog(rows: number, extra = ""): () => void {
  const options = Array.from(
    { length: rows },
    (_, index) => `<div role="option" aria-selected="false" id="row${index}" data-at="0 ${index * 20} 300 20">${extra}</div>`,
  );
  const close = dialog(`
    <div role="listbox">${options.join("")}</div>
    <div class="dialog-buttons">
      <button id="ok" class="save-button" data-at="100 600 80 30">Restore Selected</button>
      <button id="cancel" data-at="200 600 80 30">Cancel</button>
    </div>`);
  return close;
}

beforeEach(() => {
  document.body.addEventListener("mousedown", select);
  return () => document.body.removeEventListener("mousedown", select);
});
function select(event: Event) {
  const row = (event.target as HTMLElement).closest("[role=option]");
  if (!row) return;
  if (!(event as MouseEvent).ctrlKey) {
    for (const other of document.querySelectorAll("[role=option]")) other.setAttribute("aria-selected", "false");
  }
  row.setAttribute("aria-selected", "true");
}
const selected = () => [...document.querySelectorAll("[aria-selected=true]")].map((one) => one.id);

test("on the Home the buttons press the buttons on screen", () => {
  wake();
  expect(document.documentElement.dataset.padSection).toBe("actions");
  // The grey one has no letter.
  expect(badges()).toEqual({ A: "backup", X: "restore" });
  press("A");
  press("X");
  press("Y");
  expect(clicks).toEqual(["backup", "restore"]);
  go("down", 2);
  press("RB");
  press("LB");
  expect(home.move.mock.calls).toEqual([[1], [1], [5], [-5]]);
  press("View/Select");
  press("Start");
  press("B");
  hear({ type: "bothTriggers" });
  expect(home.run.mock.calls).toEqual([["delete"], ["context_menu"], ["back"], ["backup_all"]]);
});

test("while LT is down the buttons are for General", () => {
  wake();
  hold("LT");
  hear({ type: "ltHeld", on: true });
  expect(document.documentElement.dataset.padSection).toBe("general");
  expect(badges()).toEqual({ A: "new", X: "steam", St: "cloud" });
  hold("LT", "A");
  hear({ type: "press", button: "A" });
  expect(clicks).toEqual(["new"]);
  hold();
  hear({ type: "ltHeld", on: false });
  expect(badges()).toEqual({ A: "backup", X: "restore" });
});

test("differs_from_3x_the_first_press_after_the_mouse_only_brings_the_look_back", () => {
  // 3.x did the action at once: the user had not seen yet what A was for.
  press("A");
  expect(clicks).toEqual([]);
  expect(document.documentElement.dataset.pad).toBe("on");
  press("A");
  expect(clicks).toEqual(["backup"]);
});

test("the mouse ends the look and the controller waits half a second", () => {
  wake();
  pad.mouseUsed();
  expect(document.documentElement.dataset.pad).toBeUndefined();
  expect(document.querySelectorAll("[data-pad-badge], [data-pad-focus]")).toHaveLength(0);
  clock += 300;
  press("A");
  expect(document.documentElement.dataset.pad).toBeUndefined();
  clock += 300;
  press("A");
  expect(document.documentElement.dataset.pad).toBe("on");
  expect(clicks).toEqual([]);
});

test("differs_from_3x_a_button_turned_off_does_nothing", () => {
  // 3.x used the default action for "(None — disabled)".
  pad.setMappings({ ...DEFAULT_MAPPINGS, "View/Select": "", A: "" });
  wake();
  press("View/Select");
  press("A");
  expect(home.run).not.toHaveBeenCalled();
  expect(clicks).toEqual([]);
  expect(badges()).toEqual({ X: "restore" });
});

test("the button that cancels a backup is not pressed as Backup", () => {
  wake();
  document.getElementById("backup")?.classList.add("cancel-mode");
  press("A");
  expect(clicks).toEqual([]);
  expect(home.run).not.toHaveBeenCalled();
});

test("differs_from_3x_the_other_controls_of_the_home_can_be_reached", () => {
  // In 3.x the title bar and the bottom row were only for the mouse.
  wake();
  go("right");
  expect(focused()).toEqual(["backup"]);
  go("down");
  expect(focused()).toEqual(["new"]);
  press("A");
  expect(clicks).toEqual(["new"]);
  go("up", 2);
  // Up from the buttons is the list again.
  expect(focused()).toEqual([]);
  expect(document.documentElement.dataset.padSection).toBe("actions");
  go("left");
  press("B");
  expect(document.documentElement.dataset.padSection).toBe("actions");
  expect(home.run).not.toHaveBeenCalled();
  // Above the first row is the title bar, but not for an arrow held down.
  home.move.mockReturnValue(false);
  hear({ type: "move", to: "up", repeat: true });
  expect(focused()).toEqual([]);
  go("up");
  expect(focused()).toEqual(["gear"]);
  go("down");
  expect(focused()).toEqual([]);
  home.move.mockReturnValue(true);
});

test("differs_from_3x_a_dangerous_question_starts_on_the_safe_answer", () => {
  // In 3.x A answered "Yes" to every question.
  wake();
  dialog(DELETE, "dialog message-box");
  expect(focused()).toEqual(["no"]);
  expect(badges()).toEqual({ A: "no" });
  press("A");
  expect(clicks).toEqual(["no"]);
  // Start never presses the green button of a question.
  press("Start");
  expect(clicks).toEqual(["no"]);
  go("left");
  expect(badges()).toEqual({ A: "yes", B: "no" });
  press("A");
  expect(clicks).toEqual(["no", "yes"]);
});

test("the press that opened a question never answers it", () => {
  wake();
  hold("View/Select");
  hear({ type: "press", button: "View/Select" });
  dialog(DELETE, "dialog message-box");
  // Still down, and more buttons on top of it.
  go("left");
  hold("View/Select", "A");
  hear({ type: "press", button: "A" });
  expect(clicks).toEqual([]);
  expect(focused()).toEqual(["no"]);
  hold("A");
  hear({ type: "press", button: "A" });
  expect(clicks).toEqual([]);
  hold();
  press("A");
  expect(clicks).toEqual(["no"]);
});

test("the press that closed a dialog does nothing in what was below", () => {
  wake();
  const close = dialog(DELETE, "dialog message-box");
  hold("A");
  hear({ type: "press", button: "A" });
  close();
  hear({ type: "press", button: "A" });
  expect(clicks).toEqual(["no"]);
  hold();
  press("A");
  expect(clicks).toEqual(["no", "backup"]);
});

test("a list selects while the arrows move and A presses the green button", () => {
  wake();
  listDialog(8);
  expect(selected()).toEqual(["row0"]);
  expect(badges()).toEqual({ A: "ok", B: "cancel" });
  go("down", 2);
  expect(selected()).toEqual(["row2"]);
  press("RB");
  expect(selected()).toEqual(["row7"]);
  press("LB");
  expect(selected()).toEqual(["row2"]);
  press("A");
  expect(clicks).toContain("ok");
  expect(selected()).toEqual(["row2"]);
});

test("the list that arrives after the dialog gets the focus", () => {
  wake();
  dialog(`<div role="listbox" id="list"></div>
    <div class="dialog-buttons"><button id="cancel" data-at="200 600 80 30">Cancel</button></div>`);
  expect(focused()).toEqual(["cancel"]);
  const list = document.getElementById("list") as HTMLElement;
  list.innerHTML = `<div role="option" id="late" aria-selected="false" data-at="0 0 300 20"></div>`;
  pad.refresh();
  expect(focused()).toEqual(["late"]);
});

test("X uses the check box inside a row", () => {
  wake();
  listDialog(2, `<input type="checkbox" class="inner" data-at="5 0 10 10">`);
  go("down");
  press("X");
  const boxes = [...document.querySelectorAll<HTMLInputElement>(".inner")];
  expect(boxes.map((box) => box.checked)).toEqual([false, true]);
});

test("B is Esc for a dialog, and only for the top one", () => {
  wake();
  const keys: string[] = [];
  const onKey = (event: KeyboardEvent) => keys.push(event.key);
  window.addEventListener("keydown", onKey);
  listDialog(2);
  press("B");
  window.removeEventListener("keydown", onKey);
  expect(keys).toEqual(["Escape"]);
  expect(home.run).not.toHaveBeenCalled();
});

test("the focus comes back to where it was when a dialog closes", () => {
  wake();
  dialog(`<button id="one" data-at="0 0 50 20"></button><button id="two" data-at="0 40 50 20"></button>`);
  go("down");
  expect(focused()).toEqual(["two"]);
  const close = dialog(DELETE, "dialog message-box");
  expect(focused()).toEqual(["no"]);
  close();
  expect(focused()).toEqual(["two"]);
});

test("in a panel every control works with the same buttons", () => {
  wake();
  const panel = document.createElement("fieldset");
  panel.className = "panel-group";
  panel.innerHTML = `
    <label class="check-row"><input type="checkbox" id="check" data-at="0 0 200 20"></label>
    <select id="combo" data-at="0 30 200 20"><option>a</option><option>b</option></select>
    <input type="number" id="number" min="1" max="3" value="2" data-at="0 60 200 20">
    <input id="text" value="abc" data-at="0 90 200 20">
    <div class="panel-buttons">
      <button id="exit" data-pad-key="B" data-at="0 120 80 20">Exit</button>
      <button id="save" class="save-button" data-at="100 120 80 20">Save</button>
    </div>`;
  document.body.append(panel);
  settle();
  pad.refresh();
  press("A");
  expect(document.querySelector<HTMLInputElement>("#check")?.checked).toBe(true);
  const combo = document.querySelector<HTMLSelectElement>("#combo");
  const number = document.querySelector<HTMLInputElement>("#number");
  go("down");
  // Going past a choice never changes it; A opens it, B puts it back.
  go("right");
  expect(combo?.value).toBe("a");
  press("A");
  go("down", 3);
  expect(combo?.value).toBe("b");
  press("B");
  expect(combo?.value).toBe("a");
  press("A");
  go("right");
  press("A");
  expect(combo?.value).toBe("b");
  go("down");
  press("A");
  go("up", 5);
  expect(number?.value).toBe("3");
  press("A");
  go("down");
  // The browser focus is used only to write.
  expect(document.activeElement).toBe(document.body);
  press("A");
  expect(document.activeElement?.id).toBe("text");
  press("B");
  expect(document.activeElement).toBe(document.body);
  expect(clicks).not.toContain("exit");
  press("Start");
  press("B");
  expect(clicks.slice(-2)).toEqual(["save", "exit"]);
});

test("while a shortcut is chosen the buttons only say their name", () => {
  wake();
  const heard: string[][] = [];
  pad.setCapture((down) => heard.push(down));
  hold("LB");
  hear({ type: "press", button: "LB" });
  hold("LB", "A");
  hear({ type: "press", button: "A" });
  // Chosen, and still down: not an answer either.
  pad.setCapture(null);
  hear({ type: "press", button: "A" });
  expect(clicks).toEqual([]);
  expect(home.move).not.toHaveBeenCalled();
  expect(heard).toEqual([["LB"], ["LB", "A"]]);
  hold();
  press("A");
  expect(clicks).toEqual(["backup"]);
  // Ended with every button up: the next press works at once.
  pad.setCapture((down) => heard.push(down));
  hold("LB");
  hold();
  pad.setCapture(null);
  press("A");
  expect(clicks).toEqual(["backup", "backup"]);
});

test("a shortcut works on the Home, not inside a dialog", () => {
  const shortcut = (buttons: string[]): ControllerShortcut => ({
    buttons,
    action: "backup",
    targetProfile: "Game",
    inBackground: false,
    extra: {},
  });
  wake();
  const two = shortcut(["LB", "A"]);
  hear({ type: "shortcut", shortcut: two, background: false });
  expect(home.shortcut.mock.calls).toEqual([[two, false, true]]);
  dialog(DELETE, "dialog message-box");
  hear({ type: "shortcut", shortcut: two, background: false });
  expect(home.shortcut).toHaveBeenCalledTimes(1);
  // One button alone is still that button there.
  hear({ type: "shortcut", shortcut: shortcut(["A"]), background: false });
  expect(clicks).toEqual(["no"]);
  // From the tray it arrives, with a word about the open dialog.
  hear({ type: "shortcut", shortcut: two, background: true });
  expect(home.shortcut.mock.calls[1]).toEqual([two, true, false]);
  // Its question shows at once where the focus is.
  pad.mouseUsed();
  clock += 600;
  hear({ type: "shortcut", shortcut: two, background: true });
  expect(focused()).toEqual(["no"]);
});

test("coming back to the window forgets what was down", () => {
  wake();
  hold("LT");
  hear({ type: "ltHeld", on: true });
  hear({ type: "front", on: false });
  expect(document.documentElement.dataset.padSection).toBe("actions");
  hear({ type: "front", on: true });
  press("A");
  expect(clicks).toEqual(["backup"]);
});

test("without a controller the look ends", () => {
  wake();
  hear({ type: "connected", count: 0 });
  expect(document.documentElement.dataset.pad).toBeUndefined();
  hear({ type: "connected", count: 1 });
  wake();
  expect(document.documentElement.dataset.pad).toBe("on");
});

test("while a search covers the window only its Cancel can be pressed", () => {
  wake();
  const cover = document.createElement("div");
  cover.className = "drop-overlay visible blocking";
  cover.innerHTML = `<div class="panel-buttons"><button id="stop" data-pad-key="B" data-at="0 0 100 30">Cancel</button></div>`;
  document.body.append(cover);
  const close = openLayer(cover);
  go("down");
  press("B");
  close();
  expect(clicks).toEqual(["stop"]);
  expect(home.move).not.toHaveBeenCalled();
});

test("differs_from_3x_the_star_of_the_selected_row_can_be_reached", () => {
  // In 3.x the star was only for the mouse.
  const table = document.querySelector("[data-pad-list]");
  if (!table) throw new Error("no list");
  table.innerHTML = `
    <div role="row" aria-selected="true"><div id="star1" data-pad-star data-at="0 60 34 36"></div></div>
    <div role="row" aria-selected="false"><div id="star2" data-pad-star data-at="0 96 34 36"></div></div>`;
  const stars: string[] = [];
  table.addEventListener("mousedown", (event) => stars.push((event.target as HTMLElement).id));
  wake();
  go("left");
  expect(focused()).toEqual(["star1"]);
  // A is for the star now, the other buttons do as before.
  expect(badges()).toEqual({ X: "restore" });
  press("A");
  expect(stars).toEqual(["star1"]);
  expect(clicks).not.toContain("backup");
  // Up and down stay on the stars.
  const [first, second] = table.querySelectorAll("[role=row]");
  first.setAttribute("aria-selected", "false");
  second.setAttribute("aria-selected", "true");
  go("down");
  expect(home.move).toHaveBeenCalledWith(1);
  expect(focused()).toEqual(["star2"]);
  go("right");
  expect(focused()).toEqual([]);
  press("A");
  expect(clicks).toContain("backup");
  go("left");
  press("B");
  expect(focused()).toEqual([]);
  // Several rows: no star of its own, the arrow goes to the buttons.
  first.setAttribute("aria-selected", "true");
  go("left");
  expect(focused()).toEqual(["backup"]);
});
