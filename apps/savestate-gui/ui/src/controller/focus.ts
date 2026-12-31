// focus.ts — the controller in the page: one manager for the Home, the
// panels and every dialog (3.x `_ctrl_*` of SaveState_gui.py and
// controller_dialog_badger.py had code for each of them).
//
// The rule for a dialog or a panel is always the same, read from what is on
// screen: the arrows go to the nearest control, A uses it, B goes back,
// Start presses the green button, LB and RB jump. A list selects while the
// arrows move, and there A presses the green button. What has a button of
// its own says so with `data-pad-key`.
//
// A list is one thing: up and down go from row to row, out of it only from
// its first or last row, and back in to the row left before. Everywhere the
// opposite arrow takes back the last move.
//
// On the Home the arrows only move the selected profile, as in 3.x. The
// buttons do what the user chose in the settings, by pressing the same button
// on screen that the mouse would press; nothing there takes the focus.
//
// The focus of the controller is an attribute (`data-pad-focus`), never the
// focus of the browser: Tab and the text fields go on as they are.

import type { ControllerDirection, ControllerEvent, ControllerShortcut } from "../api/types";
import { tr } from "../common/i18n";
import { onLayers, topLayer } from "./layers";
import { badgeColor, badgeText, DEFAULT_MAPPINGS, nextIn, PAD_BUTTONS, PAGE_ROWS, type Rect } from "./model";

/** After the mouse was used the controller waits this long (3.x). */
const MOUSE_PAUSE_MS = 500;
/** A mouse that moves less was only touched by the table. */
const MOUSE_MOVED = 12;
/** One step of the arrows in a text that scrolls. */
const SCROLL_STEP = 60;

/** What the Home does by itself, without a button on screen. */
export interface HomeActions {
  /** Moves the selected row; at the first and the last one it stays. */
  move: (step: number) => void;
  /** `backup_all`, `context_menu`, `delete` and `back`. */
  run: (action: string) => void;
  /** `free`: no dialog and no panel is open. */
  shortcut: (shortcut: ControllerShortcut, background: boolean, free: boolean) => void;
}

const CONTROLS = [
  "button",
  "input",
  "select",
  "textarea",
  "[role=option]",
  "[data-pad-scroll]",
  "[data-pad-popup] li",
].join(",");
/** Not controls of their own: B, X or the row around them does it. */
const INSIDE = "[role=option], [data-pad-scroll]";
const NOT_CONTROLS = ".dialog-close, .language-close, [data-pad-skip], input[type=hidden]";

/** The lists: games, backups, the members of a group, shortcuts, the cloud. */
const LISTS = "[role=listbox], [role=list], .check-list, .pad-shortcut-list, .set-rail, tbody";
/** What takes back a move. */
const BACK = { up: "down", down: "up", left: "right", right: "left" } as const;
const listOf = (element: Element) => element.closest<HTMLElement>(LISTS);

type Place = { kind: "layer" | "popup" | "panel" | "home"; root: HTMLElement };

function isShown(element: Element): boolean {
  const box = element.getBoundingClientRect();
  return box.width > 0 && box.height > 0;
}

function rectOf(element: Element): Rect {
  const { left, top, right, bottom } = element.getBoundingClientRect();
  return { left, top, right, bottom };
}

/** The part of a list that is on screen: the rows scrolled away are not. */
function shownRect(list: HTMLElement): Rect {
  const rect = rectOf(list);
  for (let area = list.parentElement; area; area = area.parentElement) {
    if (!/auto|scroll/.test(getComputedStyle(area).overflowY)) continue;
    const { top, bottom } = rectOf(area);
    rect.top = Math.max(rect.top, top);
    rect.bottom = Math.min(rect.bottom, bottom);
  }
  return rect;
}

/** The one of `others` a move goes to. */
function nearest(to: ControllerDirection, from: Rect, others: HTMLElement[]): HTMLElement | null {
  const rects = others.map((other) => (other.matches(LISTS) ? shownRect(other) : rectOf(markOf(other))));
  return others[nextIn(to, from, rects)] ?? null;
}

function controlsOf(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(CONTROLS)].filter(
    (element) =>
      !element.matches(":disabled") &&
      !element.matches(NOT_CONTROLS) &&
      !element.parentElement?.closest(INSIDE) &&
      isShown(element),
  );
}

const rowsOf = (list: HTMLElement, controls: HTMLElement[]) => controls.filter((element) => listOf(element) === list);
const isOption = (element: Element) => element.matches("[role=option]") && !element.closest("[data-pad-popup]");
const isTyped = (element: Element) =>
  element.matches("textarea, input:not([type=checkbox], [type=radio], [type=button], [type=number], [type=range])");
/** The browser opens its list of choices only for the mouse and the keyboard. */
const isChoice = (element: Element): element is HTMLInputElement | HTMLSelectElement =>
  element.matches("select, input[type=number], input[type=range]");

/** The label with its check box, or the row of the cloud table (the box over
 *  the list is only itself: the titles next to it sort). */
function markOf(element: HTMLElement): HTMLElement {
  if (!element.matches("input[type=checkbox], input[type=radio]")) return element;
  return element.closest<HTMLElement>("label, tbody tr") ?? element;
}

function press(element: HTMLElement, init: MouseEventInit = {}) {
  const options = { bubbles: true, cancelable: true, button: 0, detail: 1, ...init };
  element.dispatchEvent(new MouseEvent("mousedown", options));
  element.dispatchEvent(new MouseEvent("mouseup", options));
  if (init.ctrlKey) element.dispatchEvent(new MouseEvent("click", options));
  else element.click();
}

/** React listens to the value set by the browser, not to `value =`. */
function setValue(element: HTMLInputElement | HTMLSelectElement, value: string) {
  const kind = element instanceof HTMLSelectElement ? HTMLSelectElement : HTMLInputElement;
  Object.getOwnPropertyDescriptor(kind.prototype, "value")?.set?.call(element, value);
  element.dispatchEvent(new Event("input", { bubbles: true }));
  element.dispatchEvent(new Event("change", { bubbles: true }));
}

export class PadFocus {
  private home: HomeActions | null = null;
  private mappings: Record<string, string> = DEFAULT_MAPPINGS;
  /** The look of the controller is on screen. */
  private active = false;
  private focused: HTMLElement | null = null;
  private place: Place | null = null;
  /** Where the focus was in each place and in each list, to come back to it. */
  private readonly before = new WeakMap<HTMLElement, { element: HTMLElement; index: number }>();
  /** The last move, and the arrow that takes it back. */
  private last: { from: HTMLElement; at: HTMLElement; back: ControllerDirection } | null = null;
  /** The user moved since the place opened: the first choice is over. */
  private moved = false;
  /** On the Home: LT is down, so the buttons are for General. */
  private general = false;
  /** Something opened while a button was down. */
  private mustRelease = false;
  private down: string[] = [];
  /** A text field the user opened with A. */
  private typing = false;
  /** A choice the user opened with A, and its value before. */
  private changing: { element: HTMLInputElement | HTMLSelectElement; before: string } | null = null;
  /** X chose more rows of a list: moving does not select any more. */
  private choosing = false;
  private mouseAt = -Infinity;
  private mouseMoved = 0;
  private capture: ((down: string[]) => void) | null = null;
  private observer: MutationObserver | null = null;
  private planned = false;
  private readonly marked = new Set<HTMLElement>();

  /** Follows the mouse and what opens; returns how to stop. */
  start(): () => void {
    const used = (event: Event) => {
      if (event.isTrusted) this.mouseUsed();
    };
    const moved = (event: MouseEvent) => {
      if (!event.isTrusted || !this.active) return;
      this.mouseMoved += Math.abs(event.movementX) + Math.abs(event.movementY);
      if (this.mouseMoved > MOUSE_MOVED) this.sleep();
    };
    window.addEventListener("mousedown", used, true);
    window.addEventListener("wheel", used, { capture: true, passive: true });
    window.addEventListener("mousemove", moved, true);
    const stop = onLayers(() => this.layerChanged());
    return () => {
      window.removeEventListener("mousedown", used, true);
      window.removeEventListener("wheel", used, true);
      window.removeEventListener("mousemove", moved, true);
      stop();
      this.sleep();
    };
  }

  setHome(home: HomeActions | null) {
    this.home = home;
    this.refreshSoon();
  }

  setMappings(mappings: Record<string, string>) {
    this.mappings = mappings;
    this.refreshSoon();
  }

  /** While a shortcut is being chosen the buttons only name themselves. */
  setCapture(capture: ((down: string[]) => void) | null) {
    this.capture = capture;
    // The buttons of the shortcut, still down, are not an answer.
    this.mustRelease = this.down.length > 0;
  }

  isActive(): boolean {
    return this.active;
  }

  /** A button is down now. */
  isDown(): boolean {
    return this.down.length > 0;
  }

  /** Moves the focus to something that was just added. */
  goTo(element: HTMLElement | null | undefined) {
    if (this.active && this.place && element) this.focus(element, controlsOf(this.place.root));
  }

  /** The mouse was used: its look is back, and the controller waits. */
  mouseUsed() {
    this.mouseAt = performance.now();
    this.sleep();
  }

  hear(event: ControllerEvent) {
    switch (event.type) {
      case "connected":
        if (event.count === 0) {
          this.down = [];
          this.mustRelease = false;
          this.capture?.([]);
          this.sleep();
        }
        return;
      case "front":
        // What is down now was pressed for another program (the reader
        // tells it again only after a release).
        this.down = [];
        this.mustRelease = false;
        this.general = false;
        this.capture?.([]);
        this.refresh();
        return;
      case "down":
        this.down = event.buttons;
        if (this.capture) this.capture(event.buttons);
        else if (event.buttons.length === 0) this.mustRelease = false;
        return;
      case "ltHeld":
        // Also while something waits: the release must never be lost.
        this.general = event.on;
        if (event.on && !this.capture && this.wake()) return;
        this.refresh();
        return;
      default:
    }
    if (this.capture) return;
    const now = this.findPlace();
    if (event.type === "shortcut") {
      const single = event.shortcut.buttons.length === 1 ? event.shortcut.buttons[0] : null;
      if (event.background || now?.kind === "home") {
        if (this.mustRelease && !event.background) return;
        // Its question must show at once where the focus is.
        this.wake();
        this.home?.shortcut(event.shortcut, event.background, now?.kind === "home");
      } else if (single && !this.mustRelease) {
        // In a dialog every button is only itself.
        if (single.startsWith("D-")) this.go(single.slice(2).toLowerCase() as ControllerDirection, false);
        else this.button(single);
      }
      return;
    }
    if (this.mustRelease || !now || performance.now() - this.mouseAt < MOUSE_PAUSE_MS || this.wake()) return;
    if (event.type === "move") this.go(event.to, event.repeat);
    else this.button(event.type === "press" ? event.button : "LT+RT");
    this.refreshSoon();
  }

  // ---- The look --------------------------------------------------------

  /** The first press after the mouse only brings the look back: the user
   *  could not see what it was about to do. True: it was that press. */
  private wake(): boolean {
    if (this.active) return false;
    if (performance.now() - this.mouseAt < MOUSE_PAUSE_MS) return true;
    this.active = true;
    this.mouseMoved = 0;
    this.observer = new MutationObserver(() => this.refreshSoon());
    this.observer.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["class", "disabled", "aria-selected"],
    });
    document.documentElement.dataset.pad = "on";
    this.refresh();
    return true;
  }

  private sleep() {
    if (!this.active) return;
    this.active = false;
    this.observer?.disconnect();
    this.observer = null;
    this.focused = null;
    this.changing = null;
    this.place = null;
    delete document.documentElement.dataset.pad;
    delete document.documentElement.dataset.padSection;
    this.unmark();
  }

  private unmark() {
    for (const element of this.marked) {
      element.removeAttribute("data-pad-focus");
      element.removeAttribute("data-pad-badge");
      element.removeAttribute("data-pad-changing");
      element.style.removeProperty("--pad-color");
    }
    this.marked.clear();
  }

  private markFocus(focused: HTMLElement) {
    const mark = markOf(focused);
    mark.setAttribute("data-pad-focus", "");
    if (this.changing?.element === focused) mark.setAttribute("data-pad-changing", "");
    this.marked.add(mark);
  }

  private badge(element: HTMLElement | null | undefined, button: string) {
    if (!element || element.hasAttribute("data-pad-badge")) return;
    element.setAttribute("data-pad-badge", badgeText(button));
    element.style.setProperty("--pad-color", badgeColor(button));
    this.marked.add(element);
  }

  private layerChanged() {
    if (this.down.length > 0) this.mustRelease = true;
    this.refreshSoon();
  }

  /** After React has drawn. */
  private refreshSoon() {
    if (this.planned || !this.active) return;
    this.planned = true;
    setTimeout(() => {
      this.planned = false;
      this.refresh();
    }, 0);
  }

  // ---- Where we are ------------------------------------------------------

  private findPlace(): Place | null {
    const layer = topLayer();
    const panel = document.querySelector<HTMLElement>(".panel-group");
    const root = layer ?? panel;
    if (root) {
      const popup = root.querySelector<HTMLElement>("[data-pad-popup]");
      if (popup && isShown(popup)) return { kind: "popup", root: popup };
      return { kind: layer ? "layer" : "panel", root };
    }
    const home = document.querySelector<HTMLElement>(".main-window");
    return home && this.home ? { kind: "home", root: home } : null;
  }

  /** Puts the focus and the badges where they belong now. */
  refresh() {
    if (!this.active) return;
    const place = this.findPlace();
    if (place?.root !== this.place?.root) {
      // Opened while a button is down, or closed: the same press must not
      // do anything in the new place.
      if (this.place && this.down.length > 0) this.mustRelease = true;
      this.place = place;
      this.focused = null;
      this.typing = false;
      this.changing = null;
      this.choosing = false;
      this.moved = false;
    }
    this.unmark();
    const html = document.documentElement;
    if (!place) {
      delete html.dataset.padSection;
      return;
    }
    if (place.kind === "home") {
      this.showHome(place.root);
      return;
    }
    delete html.dataset.padSection;
    const controls = controlsOf(place.root);
    if (!this.moved || !this.focused || !controls.includes(this.focused)) {
      const first = this.firstChoice(place, controls);
      if (first && first !== this.focused) this.arrive(first);
      this.focused = first;
    }
    // Only where the user went: a list that arrives late still gets the focus.
    if (this.moved) this.remember(controls);
    this.showBadges(place);
  }

  private remember(controls: HTMLElement[]) {
    const element = this.focused;
    if (!element || !this.place) return;
    this.before.set(this.place.root, { element, index: controls.indexOf(element) });
    const list = listOf(element);
    if (list) this.before.set(list, { element, index: rowsOf(list, controls).indexOf(element) });
  }

  /** Where the focus was in `root`, or what took the place of a row that is gone. */
  private lastIn(root: HTMLElement, controls: HTMLElement[]): HTMLElement | null {
    const before = this.before.get(root);
    if (!before) return null;
    return controls.includes(before.element) ? before.element : (controls[Math.min(before.index, controls.length - 1)] ?? null);
  }

  private firstChoice({ root }: Place, controls: HTMLElement[]): HTMLElement | null {
    // Back from a dialog, or the row that was here is gone.
    if (this.before.has(root)) {
      this.moved = true;
      return this.lastIn(root, controls);
    }
    const chosen = controls.find((element) => element.matches("[data-pad-first]"));
    if (chosen) return chosen;
    const isSelected = (element: HTMLElement) =>
      element.matches("[aria-selected=true], .selected, .active, .language-tile.current");
    const rows = controls.filter((element) => element.matches("[role=option], [data-pad-popup] li, .language-tile, .set-tab"));
    const first = rows.find(isSelected) ?? rows[0];
    if (first) return first;
    // The answer Enter gives: "No" for what cannot be undone.
    const answers = controls.filter((element) => element.closest(".dialog-buttons"));
    const usual = answers.find((element) => element.classList.contains("default"));
    if (usual) return usual;
    if (root.matches(".message-box")) return answers.at(-1) ?? null;
    return controls.find((element) => !element.closest(".dialog-buttons")) ?? this.greenButton(root) ?? controls[0] ?? null;
  }

  private greenButton(root: HTMLElement): HTMLElement | null {
    const all = [...root.querySelectorAll<HTMLElement>(".dialog-buttons .save-button, .panel-buttons .save-button, .note-save")];
    return all.find((element) => !element.matches(":disabled")) ?? null;
  }

  private backButton(root: HTMLElement): HTMLElement | null {
    const names = new Set([tr("Cancel"), tr("Close")]);
    const all = [...root.querySelectorAll<HTMLElement>(".dialog-buttons button, .panel-buttons button, .note-cancel")];
    return all.find((element) => names.has(element.textContent.trim()) && !element.matches(":disabled")) ?? null;
  }

  private keyButton(root: HTMLElement, button: string): HTMLElement | null {
    // The gear of the title bar belongs to the cloud panel while it is open.
    const own = `[data-pad-key="${button}"]:not(:disabled)`;
    return root.querySelector<HTMLElement>(own) ?? (root.matches(".panel-group") ? document.querySelector(`.title-bar ${own}`) : null);
  }

  private showBadges({ kind, root }: Place) {
    const focused = this.focused;
    if (focused) {
      this.markFocus(focused);
    }
    const inner = focused && isOption(focused) ? this.innerControl(focused) : null;
    if (inner) this.badge(inner.matches("button") ? inner : inner.parentElement, "X");
    for (const button of ["X", "Y", "LB", "RB", "Start", "View/Select"]) {
      this.badge(this.keyButton(root, button), button);
    }
    if (kind === "popup" || root.matches("[role=menu]")) return;
    if (focused && isOption(focused)) this.badge(this.greenButton(root), "A");
    else if (focused?.matches(".dialog-buttons button, .panel-buttons button")) this.badge(focused, "A");
    this.badge(this.keyButton(root, "B") ?? this.rejectButton(root), "B");
    if (!root.matches(".message-box") && !this.keyButton(root, "Start")) this.badge(this.greenButton(root), "Start");
  }

  private rejectButton(root: HTMLElement): HTMLElement | null {
    return root.querySelector<HTMLElement>(".dialog-buttons [data-pad-reject]") ?? this.backButton(root);
  }

  private showHome(root: HTMLElement) {
    document.documentElement.dataset.padSection = this.general ? "general" : "actions";
    const attribute = this.general ? "data-pad-general" : "data-pad-action";
    for (const button of PAD_BUTTONS) {
      const action = this.mappings[button];
      if (action) this.badge(root.querySelector<HTMLElement>(`[${attribute}="${action}"]:not(:disabled)`), button);
    }
  }

  // ---- Moves ---------------------------------------------------------------

  private go(to: ControllerDirection, repeat: boolean) {
    const place = this.findPlace();
    if (!place) return;
    if (this.changing) {
      changeValue(this.changing.element, to);
      return;
    }
    const vertical = to === "up" || to === "down";
    if (place.kind === "home") {
      // The arrows are for the list only, as in 3.x: the buttons have their
      // letters, and to the side there is nothing.
      if (vertical) this.home?.move(to === "down" ? 1 : -1);
      return;
    }
    const focused = this.focused;
    this.stopTyping();
    if (focused?.matches("[data-pad-scroll]") && vertical && scrollBy(focused, to === "down" ? SCROLL_STEP : -SCROLL_STEP)) return;
    const controls = controlsOf(place.root);
    const next = focused ? this.neighbour(to, focused, controls, repeat) : controls[0];
    if (next) {
      this.last = focused && { from: focused, at: next, back: BACK[to] };
      this.focus(next, controls);
    } else if (vertical) scrollPage(place.root, focused, to === "down" ? SCROLL_STEP : -SCROLL_STEP);
  }

  private neighbour(to: ControllerDirection, from: HTMLElement, controls: HTMLElement[], repeat: boolean): HTMLElement | null {
    const vertical = to === "up" || to === "down";
    const list = listOf(from);
    const rect = rectOf(markOf(from));
    const undone = this.last?.at === from && this.last.back === to && controls.includes(this.last.from) ? this.last.from : null;
    // Into a list from outside it is not a step of the list: there the rows come first.
    if (undone && listOf(undone) === list) return undone;
    if (list) {
      const row = nearest(to, rect, rowsOf(list, controls).filter((other) => other !== from));
      // An arrow held down stops at the end of the list.
      if (row || (vertical && repeat)) return row;
      if (vertical) {
        const { top, bottom } = shownRect(list);
        Object.assign(rect, { top, bottom });
      }
    }
    if (undone) return undone;
    // From outside a list is one thing, as big as what is seen of it.
    const others = new Set(controls.map((element) => listOf(element) ?? element));
    others.delete(list ?? from);
    // The options can be higher or lower than their section.
    const next = nearest(to, rect, [...others]) ?? (list?.matches(".set-rail") ? nearest(to, shownRect(list), [...others]) : null);
    return next?.matches(LISTS) ? this.rowToEnter(to, next, rowsOf(next, controls)) : next;
  }

  /** The selected row, or the one left before, or the first one on the way. */
  private rowToEnter(to: ControllerDirection, list: HTMLElement, rows: HTMLElement[]): HTMLElement | null {
    const selected = this.choosing ? undefined : rows.find((row) => row.getAttribute("aria-selected") === "true");
    const before = selected ?? this.lastIn(list, rows);
    if (before) return before;
    const { top, bottom } = shownRect(list);
    const seen = rows.filter((row) => {
      const rect = rectOf(markOf(row));
      return rect.bottom > top && rect.top < bottom;
    });
    return (to === "up" ? seen.at(-1) : seen[0]) ?? rows[0] ?? null;
  }

  private focus(element: HTMLElement, controls: HTMLElement[]) {
    this.focused = element;
    this.moved = true;
    this.arrive(element);
    this.remember(controls);
    markOf(element).scrollIntoView?.({ block: "nearest" });
    this.refresh();
  }

  /** A list selects the row the arrows are on, as Qt does. */
  private arrive(element: HTMLElement) {
    if (!isOption(element) || this.choosing || element.getAttribute("aria-selected") === "true") return;
    press(element);
  }

  /** LB and RB: a page of a list, or of a long text. */
  private page(place: Place, step: number) {
    let next = this.focused;
    if (next && isOption(next)) {
      const controls = controlsOf(place.root);
      const rows = controls.filter(isOption);
      next = rows[Math.min(rows.length - 1, Math.max(0, rows.indexOf(next) + step * PAGE_ROWS))];
      this.focus(next, controls);
      return;
    }
    const area = place.root.querySelector<HTMLElement>("[data-pad-scroll]") ?? next;
    scrollPage(place.root, area, step * place.root.clientHeight * 0.6);
  }

  // ---- Presses -------------------------------------------------------------

  private button(button: string) {
    const place = this.findPlace();
    if (!place) return;
    if (this.changing) {
      const { element, before } = this.changing;
      this.changing = null;
      if (button === "B" && element.value !== before) setValue(element, before);
      if (button === "A" || button === "B") return;
    }
    if (place.kind === "home") {
      this.homeButton(place.root, button);
      return;
    }
    const { root } = place;
    if (button === "B") {
      this.back(place);
      return;
    }
    if (button === "LB" || button === "RB") {
      const section = this.keyButton(root, button);
      if (section) section.click();
      // At the first and the last section there is nowhere to go.
      else if (!root.querySelector(".set-rail, .find-tabs")) this.page(place, button === "LB" ? -1 : 1);
      return;
    }
    const focused = this.focused;
    if (button === "A") {
      if (focused && isOption(focused)) this.accept(root, focused);
      else if (focused) this.use(focused);
      return;
    }
    if (button === "LT+RT") {
      // What a double click does: the setup of a cloud folder.
      const row = focused?.closest("[data-pad-double]");
      row?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
      return;
    }
    if (button === "X" && focused && isOption(focused) && this.choose(focused)) return;
    const own = this.keyButton(root, button);
    if (own) own.click();
    else if (button === "Start" && !root.matches(".message-box")) {
      this.stopTyping();
      this.greenButton(root)?.click();
    }
  }

  private accept(root: HTMLElement, option: HTMLElement) {
    // Chosen rows are what the green button uses, not the one we are on.
    if (!this.choosing && option.getAttribute("aria-selected") !== "true") press(option);
    this.greenButton(root)?.click();
  }

  private innerControl(option: HTMLElement): HTMLElement | null {
    return option.querySelector<HTMLElement>("input[type=checkbox]:not(:disabled), button:not(:disabled)");
  }

  /** X in a list: the check box or the button of the row, or one more row. */
  private choose(option: HTMLElement): boolean {
    const inner = this.innerControl(option);
    if (inner) {
      inner.click();
      return true;
    }
    if (option.closest("[aria-multiselectable=true]")) {
      this.choosing = true;
      press(option, { ctrlKey: true });
      return true;
    }
    return false;
  }

  private use(element: HTMLElement) {
    if (isTyped(element)) {
      if (this.typing) {
        this.stopTyping();
        return;
      }
      element.focus();
      if (element instanceof HTMLInputElement) element.select();
      this.typing = true;
    } else if (isChoice(element)) {
      // The arrows change it only after A: going past it must not.
      this.changing = { element, before: element.value };
    } else if (element.closest("[data-pad-popup]")) {
      press(element);
    } else if (!element.matches("[data-pad-scroll]")) {
      element.click();
    }
  }

  private stopTyping(): boolean {
    if (!this.typing) return false;
    this.typing = false;
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    return true;
  }

  private back({ kind, root }: Place) {
    if (this.stopTyping()) return;
    if (kind === "popup") {
      root.parentElement?.querySelector<HTMLElement>("button")?.click();
      return;
    }
    const own = this.keyButton(root, "B");
    if (own) own.click();
    else if (kind === "panel") this.backButton(root)?.click();
    // Every dialog and menu already knows what Esc means for it.
    else document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  }

  private homeButton(root: HTMLElement, button: string) {
    const action = this.mappings[button];
    if (!action) return;
    if (action === "page_up" || action === "page_down") {
      this.home?.move(action === "page_up" ? -PAGE_ROWS : PAGE_ROWS);
      return;
    }
    if (this.general && action === "back") {
      this.general = false;
      this.refresh();
      return;
    }
    const attribute = this.general ? "data-pad-general" : "data-pad-action";
    const all = [...root.querySelectorAll<HTMLElement>(`[${attribute}="${action}"]`)];
    if (all.length > 0) {
      // Grey on screen: nothing to do. "Cancel Backup" is another action.
      all.find((element) => !element.matches(":disabled, .cancel-mode"))?.click();
      return;
    }
    this.home?.run(action);
  }
}

/** One choice further (down, as in an open list), or one more (up). */
function changeValue(element: HTMLInputElement | HTMLSelectElement, to: ControllerDirection) {
  if (element instanceof HTMLSelectElement) {
    const values = [...element.options].filter((option) => !option.disabled);
    const at = values.findIndex((option) => option.value === element.value);
    const next = values[at + (to === "down" || to === "right" ? 1 : -1)];
    if (next) setValue(element, next.value);
    return;
  }
  // A slider goes from end to end in about 60 steps.
  const step = element.type === "range" ? Math.ceil((Number(element.max) - Number(element.min)) / 60) : 1;
  const value = Number(element.value) + (to === "up" || to === "right" ? step : -step);
  const [min, max] = [element.min === "" ? -Infinity : Number(element.min), element.max === "" ? Infinity : Number(element.max)];
  if (value >= min && value <= max) setValue(element, String(value));
}

/** False: already at the end. */
function scrollBy(area: HTMLElement, distance: number): boolean {
  const before = area.scrollTop;
  area.scrollTop += distance;
  return area.scrollTop !== before;
}

/** Scrolls the area around `from`, or the first one of `root`. */
function scrollPage(root: HTMLElement, from: HTMLElement | null, distance: number) {
  for (let area = from; area && root.contains(area); area = area.parentElement) {
    if (scrollBy(area, distance)) return;
  }
  for (const area of root.querySelectorAll<HTMLElement>("[data-pad-scroll]")) {
    if (scrollBy(area, distance)) return;
  }
}

/** The one of this page. */
export const padFocus = new PadFocus();
