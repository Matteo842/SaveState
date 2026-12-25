// @vitest-environment happy-dom
import { act, createElement, useEffect } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Service } from "../api/service";
import type { Detection, DropView } from "../api/types";
import { setLogWriter } from "../common/log";
import { FIRST_SNAKE, nextSnake } from "./BusyIndicator";
import { type DropDeps, handleDrop } from "./ProfileCreationManager";
import { type RunSearch, useSearch } from "./SearchOverlay";

let root: Root;
let search: RunSearch;
let lines: string[];
const cancelJob = vi.fn(async () => {});
const service = { cancelJob } as unknown as Service;

function Page() {
  const found = useSearch(service);
  useEffect(() => {
    search = found.search;
  });
  return found.overlay;
}
const button = () => document.querySelector<HTMLButtonElement>(".search-overlay button");
const settled = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve))));

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  lines = [];
  setLogWriter((_, text) => lines.push(text));
  cancelJob.mockClear();
  const place = document.createElement("div");
  document.body.replaceChildren(place);
  root = createRoot(place);
  await act(async () => root.render(createElement(Page)));
});
afterEach(async () => {
  await act(async () => root.unmount());
  setLogWriter(() => {});
});

const GAME: DropView = {
  kind: "game",
  request: { profileName: "Comet", installDir: null, steamAppId: null, executable: "C:\\Comet.exe", withSteamGames: false },
  existing: null,
};

/** A drop on a service whose answers come when the test wants. */
function drop(identify: Promise<DropView>, detect: Promise<Detection>) {
  const status: string[] = [];
  const dialogs = vi.fn();
  const deps = {
    service: { identifyDrop: () => identify, detectSavePaths: () => detect },
    search,
    setStatus: (text: string) => status.push(text),
    addLog: () => {},
    ask: dialogs,
    showDialog: dialogs,
    showPage: dialogs,
  } as unknown as DropDeps;
  const done = handleDrop({ text: null, paths: ["C:\\Comet.exe"], uris: [] }, deps);
  return { status, dialogs, done };
}

test("the window below is covered while a drop is searched", async () => {
  const { done, dialogs } = drop(Promise.resolve(GAME), Promise.resolve({ status: "interrupted" } as Detection));
  await act(async () => {});
  await done;
  await settled();
  expect(dialogs).not.toHaveBeenCalled();
  expect(button()).toBeNull();
});

test("Esc stops the search of the saves in the service, and nothing is created", async () => {
  let answer: (view: Detection) => void = () => {};
  const { status, dialogs, done } = drop(Promise.resolve(GAME), new Promise((resolve) => (answer = resolve)));
  await settled();
  expect(document.querySelector(".drop-overlay.blocking")).not.toBeNull();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  expect(cancelJob).toHaveBeenCalledOnce();
  // The service had just found it: the user already said no.
  answer({ status: "found", paths: [{ path: "C:\\Saves", prefix: "", rest: "C:\\Saves", score: 1, hasSaves: true }] } as Detection);
  await act(async () => void (await done));
  expect(dialogs).not.toHaveBeenCalled();
  expect(status.at(-1)).toBe("Search interrupted.");
  expect(lines).toContain("The user stopped the search: Comet");
  expect(button()).toBeNull();
});

test("Cancel leaves a slow look at the dropped file at once", async () => {
  const { status, done } = drop(new Promise(() => {}), new Promise(() => {}));
  await settled();
  await act(async () => button()!.click());
  await act(async () => void (await done));
  // No job of the service runs yet: an automatic backup must go on.
  expect(cancelJob).not.toHaveBeenCalled();
  expect(status).toEqual(["Search interrupted."]);
  expect(button()).toBeNull();
});

test("the snake of the busy bar grows at each bite and starts again when the bar is full", () => {
  const columns = 6;
  let snake = FIRST_SNAKE;
  const lengths = new Set<number>();
  for (let tick = 0; tick < 200; tick += 1) {
    snake = nextSnake(snake, columns);
    expect(snake.head).toBeLessThan(columns);
    lengths.add(snake.length);
  }
  expect([...lengths].sort()).toEqual([3, 4, 5]);
});
