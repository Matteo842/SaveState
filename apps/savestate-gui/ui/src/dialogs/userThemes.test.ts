// @vitest-environment happy-dom
// The themes of the user from the first click to the file, on the real
// window with the service of the preview (api/mockThemes.ts).

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { mockService } from "../api/mock";
import type { Service } from "../api/service";
import { setLogWriter } from "../common/log";
import { choiceOf, DARK, setUserThemes, showTheme, themeOf, userThemes } from "../common/theme";
import type { Theme } from "../common/themeFile";
import { MainWindow } from "../MainWindow";

let root: Root;
let service: Service;
const log = vi.fn();
const page = document.documentElement;
const $ = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const lines = () => log.mock.calls.map(([, text]) => text as string);

/** Lets the promises of the service end. */
const settle = () => act(async () => void (await new Promise((done) => setTimeout(done, 5))));
const click = async (element: HTMLElement) => {
  await act(async () => element.click());
  await settle();
};
const press = (text: string) => click([...document.querySelectorAll("button")].filter((one) => one.textContent!.trim() === text).at(-1)!);
const type = (field: HTMLInputElement | HTMLSelectElement, value: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field) as object, "value")!.set!.call(field, value);
    field.dispatchEvent(new Event(field instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
  });
const card = (name: string) => [...document.querySelectorAll<HTMLElement>(".theme-card")].find((one) => one.querySelector(".theme-title")!.textContent === name)!;
const cards = () => [...document.querySelectorAll(".theme-card .theme-title")].map((one) => one.textContent);
const chosen = () => $('.theme-card[aria-checked="true"] .theme-title').textContent;
const state = () => $(".theme-chosen .set-hint").textContent;
const color = (name: string, part: string) => $<HTMLInputElement>(`[data-color="${name}"] ${part}`);
const shown = (variable = "--widget-bg") => page.style.getPropertyValue(variable);
const question = () => $(".message-text")?.textContent ?? null;
const inUse = async () => {
  const { theme, themeDark, themeLight } = await service.appInfo();
  return [theme, themeDark, themeLight];
};
const esc = async () => {
  await act(async () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  await settle();
};

async function open(query = "") {
  (window as unknown as { happyDOM: { setURL: (url: string) => void } }).happyDOM.setURL(`http://localhost/?${query}`);
  service = mockService();
  const info = await service.appInfo();
  showTheme(themeOf(choiceOf(info)));
  const rows = await service.listProfiles();
  await act(async () => root.render(createElement(MainWindow, { service, info, firstList: { rows, counted: null } })));
  await click($(".settings-slot button"));
  await click([...document.querySelectorAll<HTMLElement>("[role=tab]")].find((one) => one.textContent === "Themes")!);
}

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot($("#root"));
  setLogWriter(log);
});
afterEach(async () => {
  await act(async () => root.unmount());
  setUserThemes([]);
  showTheme(DARK);
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

// ---- The section

test("files that are not themes never stop the others", async () => {
  await open("themes=many");
  expect(cards()).toEqual(["Dark", "Light", "OLED", "Arcade at night, with a name that is as", "Deep forest", "Paper"]);
  expect(lines()).toContain("The theme file half-written.json is not used: it is not valid JSON");
});

test("ours can be copied and exported, not changed or deleted", async () => {
  await open("themes=many");
  const buttons = () => [...document.querySelectorAll(".theme-chosen button")].map((one) => one.textContent);
  expect(buttons()).toEqual(["Export..."]);
  await click(card("Paper"));
  expect(buttons()).toEqual(["Edit...", "Export...", "Delete"]);
});

test("the theme in use is deleted: its side goes back to the plain one at once", async () => {
  await open("themes=many&theme=paper");
  expect([chosen(), state(), shown()]).toEqual(["Paper", "In use.", "#efe8da"]);
  await press("Delete");
  expect(question()).toContain("You are using it: SaveState goes back to Light.");
  await press("Cancel");
  expect(cards()).toContain("Paper");
  await press("Delete");
  await click($(".message-box .danger-button"));
  expect(cards()).not.toContain("Paper");
  expect([chosen(), state(), shown()]).toEqual(["Light", "In use.", ""]);
  expect(await inUse()).toEqual(["light", "dark", "light"]);
  expect(lines()).toContain('Theme "paper" deleted');
});

test("while Save works, the buttons of the themes wait: the editor would close with it", async () => {
  await open("themes=many&theme=forest");
  let done = () => {};
  const { updateSettings } = service;
  service.updateSettings = async (edit) => {
    await new Promise<void>((end) => (done = end));
    return updateSettings(edit);
  };
  const waiting = () => [...document.querySelectorAll<HTMLButtonElement>(".theme-actions button, .theme-chosen button")].map((one) => one.disabled);
  expect(waiting()).not.toContain(true);
  await press("Save");
  expect(waiting()).not.toContain(false);
  done();
  await settle();
  expect($(".theme-card")).toBeNull();
});

test("a theme only tried is deleted: the saved one is back", async () => {
  await open("themes=many&theme=forest");
  await click(card("Paper"));
  expect(state()).toBe("Only tried: press Save to keep it.");
  await press("Delete");
  expect(question()).not.toContain("You are using it");
  await click($(".message-box .danger-button"));
  expect([chosen(), shown()]).toEqual(["Deep forest", "#14201a"]);
});

test("the export proposes the name of the theme and says where the file is", async () => {
  await open("themes=many");
  const written = vi.spyOn(service, "exportTheme");
  await click(card("Deep forest"));
  await press("Export...");
  expect(written.mock.calls[0]!.slice(1, 3)).toEqual(["Themes of SaveState", "Deep forest.json"]);
  expect(JSON.parse(written.mock.calls[0]![3])).toMatchObject({ format: 1, id: "forest", author: "Marta" });
  expect(question()).toContain("C:\\Users\\Player\\Documents\\Deep forest.json");
});

// ---- Import

test("a good file is in the list and on screen, and waits for Save", async () => {
  await open("pick=good");
  await press("Import...");
  expect(question()).toBeNull();
  expect([chosen(), state(), shown()]).toEqual(["Mint", "Only tried: press Save to keep it.", "#e4f3ec"]);
  expect(await inUse()).toEqual(["dark", "dark", "light"]);
  // Cancel: the file stays, the window goes back.
  await press("Cancel");
  expect(shown()).toBe("");
  expect(userThemes().map(({ id }) => id)).toEqual(["mint"]);
});

test("Save keeps the one imported", async () => {
  await open("pick=good");
  await press("Import...");
  await press("Save");
  expect(await inUse()).toEqual(["light", "dark", "mint"]);
  expect(shown()).toBe("#e4f3ec");
});

test("several files: the good ones come in, one message for the others", async () => {
  await open("pick=several");
  await press("Import...");
  for (const words of [
    "Holiday photo.json is not a theme of SaveState.",
    "Future.json was made with a newer SaveState.",
    "Huge.json is too big to be a theme.",
    "Mint was imported. 3 of its colors were wrong and are not in it.",
  ]) {
    expect(question()).toContain(words);
  }
  await press("OK");
  expect(chosen()).toBe("Mint");
  expect(lines().filter((line) => line.includes(" refused: "))).toEqual([
    'Theme file "Holiday photo.json" refused: it is not valid JSON',
    'Theme file "Future.json" refused: it was made for a newer SaveState',
    'Theme file "Huge.json" refused: themeTooBig',
  ]);
});

test("the same theme twice is only said", async () => {
  await open("themes=many&pick=same");
  const written = vi.spyOn(service, "saveUserTheme");
  await press("Import...");
  expect(question()).toBe("The theme Deep forest is already in the list.");
  expect(written).not.toHaveBeenCalled();
});

for (const [answer, names, window] of [
  ["Keep both", ["Deep forest", "Deep forest (2)"], "#0a2a14"],
  ["Replace", ["Deep forest"], "#0a2a14"],
  ["Cancel", ["Deep forest"], ""],
] as const) {
  test(`another version of a theme: ${answer}`, async () => {
    await open("themes=many&pick=other");
    await press("Import...");
    expect(question()).toContain("You already have another version of Deep forest.");
    await press(answer);
    expect(cards().filter((name) => name!.startsWith("Deep"))).toEqual(names);
    expect(shown()).toBe(window);
  });
}

test("the theme in use is replaced: the window follows, nothing waits for Save", async () => {
  await open("themes=many&pick=other&theme=forest");
  await press("Import...");
  await press("Replace");
  expect([state(), shown()]).toEqual(["In use.", "#0a2a14"]);
});

test("a disk that does not write is told", async () => {
  await open("pick=good&themefail");
  await press("Import...");
  expect(question()).toContain("Mint.json was not imported.");
  expect(cards()).toEqual(["Dark", "Light", "OLED"]);
});

// ---- The editor

test("every change is on the window at once, and Cancel takes all of it back", async () => {
  await open("theme=oled");
  const before = page.getAttribute("style");
  await press("Create theme...");
  expect($<HTMLInputElement>(".editor-line input").value).toBe("My theme");
  await type(color("window", ".color-hex"), "#203040");
  expect(shown()).toBe("#203040");
  await click(color("window", ".color-open"));
  await type(color("window", "input[type=range]"), "0");
  expect(shown()).toBe("#402020");
  await type($<HTMLSelectElement>(".editor-line select"), "light");
  expect(page.dataset.theme).toBe("light");
  await press("Cancel");
  expect(question()).toContain("Leave without saving the theme My theme?");
  await press("Go on editing");
  expect(shown()).toBe("#402020");
  await esc();
  await press("Leave");
  expect(page.getAttribute("style")).toBe(before);
  expect(page.dataset.theme).toBe("dark");
  expect([chosen(), state(), userThemes()]).toEqual(["OLED", "In use.", []]);
});

test("without changes no way out asks", async () => {
  await open();
  await press("Create theme...");
  await esc();
  expect([question(), chosen()]).toEqual([null, "Dark"]);
});

test("a color goes back to what it was", async () => {
  await open();
  await press("Create theme...");
  expect(color("accent", ".color-back").disabled).toBe(true);
  await type(color("accent", ".color-hex"), "00ff00");
  expect(shown("--accent")).toBe("#00ff00");
  await click(color("accent", ".color-back"));
  expect([color("accent", ".color-hex").value, shown("--accent")]).toEqual(["#a10808", ""]);
});

test("a color half written changes nothing", async () => {
  await open();
  await press("Create theme...");
  const field = color("window", ".color-hex");
  await type(field, "#12");
  expect(shown()).toBe("");
  await act(async () => field.dispatchEvent(new FocusEvent("focusout", { bubbles: true })));
  expect(field.value).toBe("#2d2d2d");
});

test("a new theme is written, shown, and waits for Save", async () => {
  await open("themes=many");
  await press("Create theme...");
  await type(color("window", ".color-hex"), "#203040");
  await type($<HTMLInputElement>(".editor-line input"), "Paper");
  const written = vi.spyOn(service, "saveUserTheme");
  await press("Save theme");
  // There is a Paper already.
  expect(written.mock.calls[0]!.slice(0, 2)).toEqual(["paper-2", "dark"]);
  expect([chosen(), state(), shown()]).toEqual(["Paper (2)", "Only tried: press Save to keep it.", "#203040"]);
  await press("Save");
  expect(await inUse()).toEqual(["dark", "paper-2", "light"]);
});

test("a theme needs a name", async () => {
  await open();
  await press("Create theme...");
  await type($<HTMLInputElement>(".editor-line input"), "  ");
  await press("Save theme");
  expect($(".editor-line [role=alert]").textContent).toBe("Write a name for the theme.");
  expect(userThemes()).toEqual([]);
});

test("the theme in use is changed: the window keeps the change, the settings have nothing to save", async () => {
  await open("themes=many&theme=arcade");
  const { details } = userThemes().find(({ id }) => id === "arcade") as Theme;
  await press("Edit...");
  await type(color("window", ".color-hex"), "#001122");
  await press("Save theme");
  expect([state(), shown()]).toEqual(["In use.", "#001122"]);
  expect($(".set-changed").textContent).toBe("");
  // What the editor does not show is still there.
  expect(userThemes().find(({ id }) => id === "arcade")!.details).toEqual(details);
});

test("a theme in use that goes to the other side is still the one in use", async () => {
  await open("themes=many&theme=forest");
  await press("Edit...");
  await type($<HTMLSelectElement>(".editor-line select"), "light");
  await press("Save theme");
  expect([chosen(), state()]).toEqual(["Deep forest", "In use."]);
  expect(await inUse()).toEqual(["light", "dark", "forest"]);
});

test("what is hard to read is told next to its color, and the tools stay readable", async () => {
  await open();
  await press("Create theme...");
  expect(document.querySelectorAll(".color-warning").length).toBe(0);
  await type(color("text", ".color-hex"), "#3a3a3a");
  expect(color("text", ".color-warning").textContent).toBe("Hard to read on: Window, Messages and menus, Lists and fields, Buttons.");
  expect(color("window", ".color-warning").textContent).toBe("The text is hard to read here.");
  expect(color("accent", ".color-warning")).toBeNull();
  expect($(".editor-tools").dataset.theme).toBe("dark");
  // It does not stop who wants it so; the window then has its way back.
  await press("Save theme");
  expect($(".theme-notice").textContent).toContain("Go back to Dark");
  await click($(".theme-notice button"));
  expect([chosen(), $(".theme-notice")]).toEqual(["Dark", null]);
});

test("a saved theme nobody can read has its way back at the start, also in the questions", async () => {
  await open("themes=hard&theme=mist");
  await press("Delete");
  expect($(".dialog-backdrop").dataset.theme).toBe("light");
  await press("Cancel");
  await click($(".theme-notice button"));
  expect([chosen(), shown(), $(".theme-notice")]).toEqual(["Light", "", null]);
  expect(await inUse()).toEqual(["light", "dark", "light"]);
});

test("parts with a color of their own can be made to follow", async () => {
  await open("theme=oled");
  await press("Create theme...");
  await click(color("ok", ".color-open"));
  await type(color("ok", ".color-hex"), "#00aa00");
  expect(shown("--save-bg")).toBe("#0c3a20");
  await press("Make them follow");
  expect(shown("--save-bg")).not.toBe("#0c3a20");
  expect(shown("--danger-bg")).toBe("#4a0f0f");
  await press("Remove them");
  expect($(".editor-details")).toBeNull();
});

test("the window can be looked at, and nothing in it can be pressed", async () => {
  await open();
  await press("Create theme...");
  await press("See the window");
  expect($(".content").inert).toBe(true);
  expect($(".content").className).not.toContain("panel-open");
  expect([...document.querySelectorAll<HTMLButtonElement>(".title-bar button")].slice(0, 3).every((one) => one.disabled)).toBe(true);
  await esc();
  expect([$(".look-bar"), $(".content").inert, question()]).toEqual([null, false, null]);
});

test("SaveState asks before it closes over a theme half made", async () => {
  await open();
  const unsaved = vi.spyOn(service, "setUnsaved");
  const quit = vi.spyOn(service, "quit");
  await press("Create theme...");
  expect(unsaved).toHaveBeenLastCalledWith(false);
  await type(color("window", ".color-hex"), "#203040");
  expect(unsaved).toHaveBeenLastCalledWith(true);
  const { askToClose } = window as unknown as { askToClose: () => void };
  await act(async () => askToClose());
  await press("Go on editing");
  expect(quit).not.toHaveBeenCalled();
  await act(async () => askToClose());
  await press("Leave");
  expect(quit).toHaveBeenCalledTimes(1);
});
