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
  move: vi.fn<HomeActions["move"]>(moveRow),
  run: vi.fn<HomeActions["run"]>(),
  shortcut: vi.fn<HomeActions["shortcut"]>(),
};
/** The selected row of the Home, moved as MainWindow does. */
let homeRow = -1;
let rowCount = 4;
function moveRow(step: number) {
  if (rowCount > 0) homeRow = homeRow < 0 ? 0 : Math.min(rowCount - 1, Math.max(0, homeRow + step));
}
/** The buttons pressed, by id. */
let clicks: string[] = [];

const HOME = `
  <div class="main-window">
    <button id="gear" data-at="600 0 28 28">gear</button>
    <div class="profile-table" data-at="0 40 700 300">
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
    <button id="log" data-at="600 440 28 28">log</button>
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
  homeRow = -1;
  rowCount = 4;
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

test("on the Home the arrows only move the selected profile", () => {
  wake();
  const never = () => {
    expect(focused()).toEqual([]);
    expect(document.documentElement.dataset.padSection).toBe("actions");
  };
  // Pressed again and again, not only held: it stays on the last row.
  for (let at = 0; at < 12; at += 1) {
    go("down");
    never();
  }
  expect(homeRow).toBe(3);
  go("up");
  expect(homeRow).toBe(2);
  for (const to of ["left", "right"] as const) {
    go(to, 3);
    never();
    go("down");
    go("up");
    expect(homeRow).toBe(2);
  }
  for (let at = 0; at < 12; at += 1) {
    go("up");
    never();
  }
  expect(homeRow).toBe(0);
  go("down");
  expect(homeRow).toBe(1);
  // A is still for "Backup", wherever the arrows were pressed.
  press("A");
  expect(clicks).toEqual(["backup"]);
});

test("with no profile the arrows do nothing and the letters still work", () => {
  rowCount = 0;
  document.querySelector(".profile-table")?.remove();
  wake();
  for (const to of ["down", "up", "left", "right"] as const) go(to, 2);
  expect(focused()).toEqual([]);
  expect(badges()).toEqual({ A: "backup", X: "restore" });
  hold("LT");
  hear({ type: "ltHeld", on: true });
  go("right");
  expect(focused()).toEqual([]);
  expect(badges()).toEqual({ A: "new", X: "steam", St: "cloud" });
  hold("LT", "A");
  hear({ type: "press", button: "A" });
  expect(clicks).toEqual(["new"]);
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

test("a list is left at its end and entered again on the same row", () => {
  wake();
  // The first two rows and the last ones are scrolled away, the last ones
  // over the buttons.
  const rows = Array.from({ length: 12 }, (_, at) => `<div role="option" aria-selected="false" id="row${at}" data-at="0 ${60 + at * 20} 300 20"></div>`);
  dialog(`
    <input id="filter" data-at="0 40 300 20">
    <div role="listbox" data-at="0 100 300 100">${rows.join("")}</div>
    <div class="dialog-buttons">
      <button id="ok" class="save-button" data-at="0 210 80 30">OK</button>
      <button id="cancel" data-at="100 210 80 30">Cancel</button>
    </div>`);
  go("down", 5);
  expect(focused()).toEqual(["row5"]);
  // Held down it stops at the last row; pressed again it goes on.
  go("down", 20);
  expect(focused()).toEqual(["row11"]);
  go("down");
  expect(focused()).toEqual(["cancel"]);
  go("left");
  // To the side of a button there is no row, not even a hidden one.
  go("left");
  expect(focused()).toEqual(["ok"]);
  go("up");
  expect(focused()).toEqual(["row11"]);
  go("up", 30);
  expect(focused()).toEqual(["row0"]);
  go("up");
  expect(focused()).toEqual(["filter"]);
  expect(selected()).toEqual(["row0"]);
  go("down");
  expect(focused()).toEqual(["row0"]);
});

test("the table of the cloud is entered again on the row left before", () => {
  wake();
  const panel = document.createElement("fieldset");
  panel.className = "panel-group";
  const rows = Array.from({ length: 9 }, (_, at) => `<tr data-at="0 ${40 + at * 20} 600 20"><td><input type="checkbox" id="check${at}" data-at="5 ${42 + at * 20} 14 14"></td></tr>`);
  // Five rows are seen.
  panel.innerHTML = `
    <button id="all" data-at="500 0 100 20"></button>
    <div style="overflow-y: scroll" data-at="0 40 600 100"><table><tbody data-at="0 40 600 180">${rows.join("")}</tbody></table></div>
    <button id="refresh" data-at="0 150 100 30"></button>
    <button id="upload" data-at="200 150 100 30"></button>`;
  document.body.append(panel);
  settle();
  const at = () => document.querySelector("[data-pad-focus] input")?.id ?? focused()[0];
  pad.refresh();
  expect(at()).toBe("all");
  go("down");
  expect(at()).toBe("check0");
  go("down", 3);
  go("right");
  expect(at()).toBe("check3");
  go("down", 20);
  go("down");
  expect(at()).toBe("upload");
  go("up");
  expect(at()).toBe("check8");
  go("up", 20);
  go("up");
  expect(at()).toBe("all");
  go("down");
  expect(at()).toBe("check0");
});

test("the setup of a cloud folder and the order of the list are reached with the arrows", () => {
  wake();
  const panel = document.createElement("fieldset");
  panel.className = "panel-group";
  const row = (at: number, extra = "") =>
    `<tr data-at="0 ${60 + at * 36} 600 36"><td><input type="checkbox" id="check${at}" ${at === 0 ? "data-pad-first" : ""} data-at="10 ${70 + at * 36} 15 15"></td><td>${extra}</td></tr>`;
  panel.innerHTML = `
    <button id="disconnect" data-at="500 0 100 30"></button>
    <table>
      <thead><tr data-at="0 40 600 20"><th><input type="checkbox" id="every" data-at="10 42 15 15"></th><th><button id="byState" data-at="350 40 150 20"></button></th></tr></thead>
      <tbody data-at="0 60 600 108">${row(0)}${row(1, `<button id="setup" data-at="350 102 120 24"></button>`)}${row(2)}</tbody>
    </table>
    <button id="close" data-pad-key="B" data-at="500 200 80 30"></button>`;
  document.body.append(panel);
  settle();
  const at = () => document.querySelector("[data-pad-focus] input")?.id ?? focused()[0];
  pad.refresh();
  expect(at()).toBe("check0");
  go("down");
  expect(at()).toBe("check1");
  go("right");
  expect(at()).toBe("setup");
  press("A");
  expect(clicks).toContain("setup");
  go("left");
  expect(at()).toBe("check1");
  go("up");
  expect(at()).toBe("check0");
  go("up");
  expect(at()).toBe("byState");
  press("A");
  expect(clicks).toContain("byState");
  go("left");
  expect(at()).toBe("every");
  go("right");
  expect(at()).toBe("byState");
  press("B");
  expect(clicks).toContain("close");
});

test("the opposite arrow takes back the last move", () => {
  wake();
  // Under the two buttons on the right there is only one field, on the left.
  dialog(`
    <input id="path" data-at="0 0 300 20"><button id="browse" data-at="310 0 40 20"></button>
    <label class="check-row" data-at="0 30 300 20"><input type="checkbox" id="own" data-at="0 30 20 20"></label>
    <button id="reset" data-at="0 60 80 20"></button>`);
  const at = () => document.querySelector("[data-pad-focus] input")?.id ?? focused()[0];
  go("right");
  expect(at()).toBe("browse");
  go("down");
  expect(at()).toBe("own");
  go("up");
  expect(at()).toBe("browse");
  // Only the last one: from further down the way is the usual one.
  go("down", 2);
  expect(at()).toBe("reset");
  go("up", 2);
  expect(at()).toBe("path");
});

test("a list never entered before starts from the nearest row that is seen", () => {
  wake();
  const rows = Array.from({ length: 9 }, (_, at) => `<div role="listitem"><button id="bin${at}" data-at="560 ${40 + at * 20} 20 20"></button></div>`);
  dialog(`
    <div role="list" data-at="0 40 600 100">${rows.join("")}</div>
    <button id="start" data-pad-first data-at="0 150 100 30"></button>`);
  expect(focused()).toEqual(["start"]);
  go("up");
  expect(focused()).toEqual(["bin4"]);
  // The row is taken away: the one that took its place.
  document.getElementById("bin4")?.parentElement?.remove();
  settle();
  pad.refresh();
  expect(focused()).toEqual(["bin5"]);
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
      <button id="exit" data-pad-key="B" data-at="0 120 80 20">Cancel</button>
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

test("the settings: LB and RB change section, the arrows go from the sections to the options and back", () => {
  wake();
  const panel = document.createElement("fieldset");
  panel.className = "panel-group";
  panel.innerHTML = `
    <div class="set-rail" data-at="0 0 150 400">
      <button id="one" class="set-tab" data-pad-key="LB" aria-selected="false" data-at="0 0 150 38">One</button>
      <button id="two" class="set-tab" aria-selected="true" data-at="0 40 150 38">Two</button>
      <button id="three" class="set-tab" data-pad-key="RB" aria-selected="false" data-at="0 80 150 38">Three</button>
    </div>
    <label id="row" data-at="170 200 500 50">
      <input type="number" id="hours" min="1" max="9" value="3" data-at="500 210 60 30">
      <input type="checkbox" id="periodic" checked data-at="600 210 36 20">
    </label>
    <div class="panel-buttons"><button id="save" class="save-button" data-at="500 420 80 20">Save</button></div>`;
  document.body.append(panel);
  settle();
  pad.refresh();
  const at = () => document.querySelector("[data-pad-focus]")?.id;
  expect(at()).toBe("two");
  press("RB");
  press("LB");
  expect(clicks).toEqual(["three", "one"]);
  // The option is lower than every section: the list is one thing.
  go("right");
  expect(at()).toBe("row");
  go("right");
  expect(at()).toBe("hours");
  go("left");
  expect(at()).toBe("row");
  press("A");
  expect(document.querySelector<HTMLInputElement>("#periodic")?.checked).toBe(false);
  go("left");
  expect(at()).toBe("two");
});
