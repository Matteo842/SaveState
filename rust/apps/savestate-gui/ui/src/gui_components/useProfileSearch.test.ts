// @vitest-environment happy-dom
// The search of the Home on a small page: which keys open the field, and
// what closes it. The keys that go in a field with the focus are the
// browser's own work: `write` stands for them.

import { act, createElement, StrictMode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { useProfileSearch } from "./useProfileSearch";

let root: Root;

function Page({ covered = false, hasProfiles = true }: { covered?: boolean; hasProfiles?: boolean }) {
  const { search, box, write } = useProfileSearch({ covered, hasProfiles });
  return createElement(
    "div",
    null,
    createElement("div", { className: "profile-table", tabIndex: 0 }),
    createElement("button", { type: "button" }),
    createElement("textarea"),
    search !== null &&
      createElement("input", { ref: box, className: "search-box", value: search, onChange: (event) => write(event.target.value) }),
  );
}
const show = (props = {}) => act(async () => root.render(createElement(StrictMode, null, createElement(Page, props))));
const one = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const field = () => document.querySelector<HTMLInputElement>(".search-box");
/** True when the page took the key for itself. */
const key = async (name: string, init: KeyboardEventInit = {}, target: Element = document.activeElement ?? document.body) => {
  const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...init });
  await act(async () => void target.dispatchEvent(event));
  return event.defaultPrevented;
};
const write = (text: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field(), text);
    field()!.dispatchEvent(new Event("input", { bubbles: true }));
  });

beforeEach(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(one("#root"));
  await show();
});
afterEach(async () => {
  await act(async () => root.unmount());
  vi.unstubAllGlobals();
});

test("a character opens the field, is its first letter and gives it the focus", async () => {
  expect(field()).toBeNull();
  expect(await key("H", { shiftKey: true })).toBe(true);
  expect(field()!.value).toBe("H");
  expect(document.activeElement).toBe(field());
  expect(field()!.selectionStart).toBe(1);
  // From here the keys belong to the field.
  expect(await key("o")).toBe(false);
  expect(field()!.value).toBe("H");
});

test("the field has the focus before the next key", () => {
  document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "n", bubbles: true, cancelable: true }));
  expect(document.activeElement).toBe(field());
  expect(field()!.value).toBe("n");
});

test.each([
  [" ", {}],
  ["Enter", {}],
  ["Tab", {}],
  ["Escape", {}],
  ["Backspace", {}],
  ["ArrowDown", {}],
  ["F5", {}],
  ["Dead", {}],
  ["a", { ctrlKey: true }],
  ["a", { altKey: true }],
  ["a", { metaKey: true }],
  ["@", { ctrlKey: true, altKey: true }],
])("%j %j does not open it, and keeps its own use", async (name, init) => {
  one("button").focus();
  expect(await key(name, init)).toBe(false);
  expect(field()).toBeNull();
});

test("it opens with the focus on a button or on the list, not in another field", async () => {
  one("textarea").focus();
  expect(await key("a")).toBe(false);
  expect(field()).toBeNull();
  for (const place of ["button", ".profile-table"]) {
    one(place).focus();
    await key("a");
    expect(field()!.value).toBe("a");
    await key("Escape");
  }
});

test("out of the open field, a character goes on with its text", async () => {
  await key("a");
  one("button").focus();
  await key("b");
  expect(field()!.value).toBe("ab");
  expect(document.activeElement).toBe(field());
});

test("an empty text closes the field, the list has the focus, and typing opens it again", async () => {
  for (const letter of ["a", "b", "c"]) {
    await key(letter);
    expect(field()!.value).toBe(letter);
    await write("");
    expect(field()).toBeNull();
    expect(document.activeElement).toBe(one(".profile-table"));
  }
});

test("opened with Ctrl+F it stays empty until something is written and taken away", async () => {
  expect(await key("f", { ctrlKey: true })).toBe(true);
  expect(field()!.value).toBe("");
  expect(document.activeElement).toBe(field());
  await key("Backspace");
  await key("f", { ctrlKey: true });
  expect(field()).not.toBeNull();
  await write("x");
  expect(field()!.value).toBe("x");
  await write("");
  expect(field()).toBeNull();
});

test("Ctrl+F on an open field keeps its text", async () => {
  await key("a");
  await key("f", { ctrlKey: true });
  expect(field()!.value).toBe("a");
});

test("Esc closes it, with or without a text", async () => {
  await key("a");
  await key("Escape");
  expect(field()).toBeNull();
  await key("f", { ctrlKey: true });
  await key("Escape");
  expect(field()).toBeNull();
});

test("with something over the Home no key reaches it", async () => {
  await show({ covered: true });
  await key("a");
  await key("f", { ctrlKey: true });
  expect(field()).toBeNull();
  await show();
  await key("a");
  await show({ covered: true });
  await key("Escape");
  expect(field()!.value).toBe("a");
});

test("without profiles typing opens nothing", async () => {
  await show({ hasProfiles: false });
  await key("a");
  expect(field()).toBeNull();
});
