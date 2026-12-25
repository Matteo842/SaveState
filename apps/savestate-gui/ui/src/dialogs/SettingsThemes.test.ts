// @vitest-environment happy-dom
// The section "Themes" of the settings: a click shows a theme, Save keeps it,
// any other way out takes it back.

import { act, createElement, useEffect, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Service } from "../api/service";
import type { SettingsView } from "../api/types";
import { setLogWriter } from "../common/log";
import type { ThemeChoice } from "../common/theme";
import type { Theme } from "../common/themeFile";
import { SettingsPanel } from "./SettingsDialog";

const VIEW = {
  backupBaseDir: "C:\\Backups",
  maxBackups: 5,
  maxSourceSizeMb: 500,
  compression: "standard",
  checkFreeSpace: true,
  portable: false,
  portableAvailable: true,
  checkUpdates: true,
  minimizeToTray: false,
  periodicSync: false,
  autoBackupProfiles: [],
  showProfileIcons: true,
  shortenPaths: true,
  language: "en",
} as unknown as SettingsView;

let root: Root;
/** The theme the window is trying, each time it changes. */
const onTried = vi.fn((_theme: Theme | null) => {});
const tried = () => onTried.mock.lastCall![0]?.id ?? null;
const log = vi.fn();
const onDone = vi.fn();
const onSaveTheme = vi.fn(async (_theme: Theme) => {});
const ask = vi.fn(async (_options: unknown): Promise<string | null> => "ok");
const updateSettings = vi.fn(async () => false);

function Window({ themes }: { themes: ThemeChoice }) {
  const [triedTheme, setTriedTheme] = useState<Theme | null>(null);
  useEffect(() => onTried(triedTheme), [triedTheme]);
  const service = {
    settingsForEdit: async () => VIEW,
    autostartState: async () => ({ view: null, problem: { code: "autostartUnsupported" } }),
    updateSettings,
  } as unknown as Service;
  const [shown, setShown] = useState(true);
  if (!shown) return null;
  return createElement(SettingsPanel, {
    service,
    version: "4.0",
    ask,
    addLog: () => {},
    themes,
    triedTheme,
    onTryTheme: setTriedTheme,
    onSaveTheme,
    onThemesInUse: () => {},
    onThemeEditor: () => {},
    onCheckUpdates: () => {},
    onDone: (saved) => {
      onDone(saved);
      setShown(false);
    },
  });
}

const button = (text: string) => [...document.querySelectorAll("button")].find((one) => one.textContent!.trim() === text)!;
const press = (text: string) => act(async () => button(text).click());
const chosen = () => document.querySelector('.theme-card[aria-checked="true"] .theme-name')!.textContent;
const unsaved = () => document.body.textContent!.includes("Unsaved changes");

async function open(themes: ThemeChoice = { side: "dark", dark: "dark", light: "light" }) {
  await act(async () => root.render(createElement(Window, { themes })));
  await press("Themes");
}

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(document.querySelector("#root")!);
  setLogWriter(log);
});
afterEach(async () => {
  await act(async () => root.unmount());
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

test("a click shows the theme at once and saves nothing", async () => {
  await open();
  expect([chosen(), unsaved(), tried()]).toEqual(["Dark", false, null]);
  await press("OLED");
  expect([chosen(), unsaved(), tried()]).toEqual(["OLED", true, "oled"]);
  expect(document.querySelector(".theme-hint")!.textContent).toBe("The sun and moon button at the top switches between OLED and Light.");
  expect(onSaveTheme).not.toHaveBeenCalled();
  expect(log).toHaveBeenCalledWith("info", "Theme shown: oled (not saved yet)");
});

test("the saved theme again: nothing is left to save", async () => {
  await open();
  await press("OLED");
  await press("Dark");
  expect([chosen(), unsaved(), tried()]).toEqual(["Dark", false, null]);
});

test("Cancel takes it back", async () => {
  await open({ side: "light", dark: "oled", light: "light" });
  expect(chosen()).toBe("Light");
  await press("Dark");
  expect(tried()).toBe("dark");
  await press("Cancel");
  expect(onDone).toHaveBeenCalledWith(null);
  expect(tried()).toBeNull();
  expect(onSaveTheme).not.toHaveBeenCalled();
});

test("so does anything else that closes the settings", async () => {
  await open();
  await press("OLED");
  // As the gear of the title bar does: the panel goes away without a word.
  const onTryTheme = vi.fn();
  const props = { version: "4.0", ask, addLog: () => {}, onSaveTheme, onThemesInUse: () => {}, onThemeEditor: () => {}, onCheckUpdates: () => {}, onDone, onTryTheme };
  const service = { settingsForEdit: async () => VIEW, autostartState: async () => ({ view: null, problem: null }) } as unknown as Service;
  const themes: ThemeChoice = { side: "dark", dark: "dark", light: "light" };
  await act(async () => root.render(createElement(SettingsPanel, { ...props, service, themes, triedTheme: null })));
  onTryTheme.mockClear();
  await act(async () => root.render(null));
  expect(onTryTheme).toHaveBeenCalledWith(null);
});

test("Save keeps it, after the other settings", async () => {
  await open();
  await press("OLED");
  await press("Save");
  expect(updateSettings).toHaveBeenCalledTimes(1);
  expect(onSaveTheme.mock.calls.map(([theme]) => theme.id)).toEqual(["oled"]);
  expect(onDone).toHaveBeenCalledTimes(1);
});

test("a theme that cannot be saved is told, and the settings stay open", async () => {
  onSaveTheme.mockRejectedValueOnce({ code: "io", message: "disk full" });
  await open();
  await press("OLED");
  await press("Save");
  expect(ask.mock.calls.map(([options]) => (options as { title: string }).title)).toEqual(["Save Error"]);
  expect(onDone).not.toHaveBeenCalled();
  expect(chosen()).toBe("OLED");
});
