// @vitest-environment happy-dom
// The window of WebDAV as the user sees it: what it asks for, what it sends,
// and the answers of the test.

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Service } from "../api/service";
import type { ProviderSetup, WebDavSetup } from "../api/types";
import { WebdavConfigDialog } from "./WebdavConfigDialog";

const SAVED: WebDavSetup = {
  url: "https://cloud.example.com/remote.php/webdav/",
  username: "player",
  verifySsl: true,
  useDigest: false,
  autoConnect: false,
  passwordSaved: true,
};

let root: Root;
const tests: { setup: ProviderSetup; answer: () => void; refuse: (error: unknown) => void }[] = [];
const cloudTest = vi.fn((setup: ProviderSetup) => new Promise<void>((answer, refuse) => tests.push({ setup, answer, refuse })));
const cloudSaveSetup = vi.fn(async (_setup: ProviderSetup) => {});
const onSaved = vi.fn();
const ask = vi.fn(async () => null);

async function open(initial: WebDavSetup) {
  const service = { cloudTest, cloudSaveSetup } as unknown as Service;
  await act(async () => root.render(createElement(WebdavConfigDialog, { service, initial, ask, onSaved, onClose: () => {} })));
}
const field = (name: string) => document.querySelector<HTMLInputElement>(`input[aria-label="${name}"]`)!;
const answer = () => document.querySelector(".cloud-test")!;
const problems = () => [...document.querySelectorAll(".set-hint.problem")].map((one) => one.textContent);
const press = (text: string) =>
  act(async () => [...document.querySelectorAll("button")].find((one) => one.textContent === text)!.click());
const type = (name: string, value: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field(name), value);
    field(name).dispatchEvent(new Event("input", { bubbles: true }));
  });

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(document.querySelector("#root")!);
});
afterEach(async () => {
  await act(async () => root.unmount());
  tests.length = 0;
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

test("a missing field is said at the field, and nothing is sent", async () => {
  await open({ ...SAVED, url: "", username: "", passwordSaved: false });
  expect(problems()).toEqual([]);
  await press("Save");
  await press("Test Connection");
  expect(problems()).toEqual(["Please enter a WebDAV URL.", "Please enter a username.", "Please enter a password."]);
  expect(document.activeElement).toBe(field("WebDAV URL"));
  expect([cloudSaveSetup, cloudTest, ask].map((one) => one.mock.calls.length)).toEqual([0, 0, 0]);
  await type("WebDAV URL", SAVED.url);
  expect(problems()).toEqual(["Please enter a username.", "Please enter a password."]);
});

test("an empty password keeps the saved one, only for the same user", async () => {
  await open(SAVED);
  expect(field("Password").placeholder).toBe("Password saved");
  await type("Username", "other");
  expect(field("Password").placeholder).toBe("");
  await press("Save");
  expect(problems()).toEqual(["Please enter a password."]);
  await type("Username", "player");
  await press("Save");
  expect(cloudSaveSetup.mock.calls).toEqual([[{ kind: "webdav", ...SAVED }]]);
  expect(onSaved).toHaveBeenCalledOnce();
});

test("the answer of an old test is not shown for newer values", async () => {
  await open(SAVED);
  await press("Test Connection");
  expect(answer().className).toContain("working");
  await type("Username", "other");
  await type("Password", "new");
  expect(answer().className).not.toContain("working");
  await press("Test Connection");
  await act(async () => tests[0].answer());
  expect(answer().className).toContain("working");
  await act(async () => tests[1].refuse({ code: "cloudAuth", message: "", details: [] }));
  expect(answer().className).toContain("failed");
  expect(answer().textContent).toBe("Username or password is wrong.");
  await type("Password", "newer");
  expect(answer().className).not.toContain("failed");
});
