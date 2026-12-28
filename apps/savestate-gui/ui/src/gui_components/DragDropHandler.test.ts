// @vitest-environment happy-dom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { Service } from "../api/service";
import { DragDropOverlay } from "./DragDropHandler";
import { useSearch } from "./SearchOverlay";

let root: Root;
let givePaths: (paths: string[]) => void;
let endSearch: () => void;
const service = {
  showWindow: async () => {},
  droppedPaths: () => new Promise<string[]>((resolve) => (givePaths = resolve)),
} as unknown as Service;

function Page() {
  const { overlay, searching, search } = useSearch(service);
  const onDrop = async () => void (await search("game", () => new Promise<void>((resolve) => (endSearch = resolve))));
  return [createElement(DragDropOverlay, { key: "drop", service, enabled: !searching, onDrop }), overlay];
}

/** The words on screen now. */
const words = () => [...document.querySelectorAll(".drop-overlay.visible .drop-overlay-text")].map((text) => text.textContent);

function drag(type: string) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(event, { dataTransfer: { types: ["Files"], files: [], getData: () => "", dropEffect: "none" } });
  return act(async () => void document.dispatchEvent(event));
}

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const place = document.createElement("div");
  document.body.replaceChildren(place);
  root = createRoot(place);
  await act(async () => root.render(createElement(Page)));
});
afterEach(() => act(async () => root.unmount()));

test("the drop says at once that it searches, and only that until the end", async () => {
  await drag("dragenter");
  expect(words()).toEqual(["Drop Here"]);
  // Before the paths of the files are known.
  await drag("drop");
  expect(words()).toEqual(["Searching..."]);
  await act(async () => givePaths(["C:\\Comet.exe"]));
  expect(words()).toEqual(["Searching..."]);
  await act(async () => endSearch());
  expect(words()).toEqual([]);
});
