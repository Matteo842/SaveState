// mockThemes.ts — the themes of the user in the browser preview. The states
// are chosen in the address:
//   ?themes=many       a few of different kinds, one with broken files next
//                      to it; =hard: one whose text cannot be read, in use
//                      with ?theme=mist, and one of clashing colors
//   ?pick=good|partly|broken|newer|big|same|other|several|cancel
//                      what the user chooses in "Import..."
//   ?themefail         the folder cannot be written

import { setUserThemes, type ThemeChoice } from "../common/theme";
import type { Service } from "./service";
import type { PickedTheme, ThemeFile, ThemesInUse } from "./types";

type Colors = Record<string, string>;

const file = (id: string, name: string, author: string, base: string, colors: Colors, more: object = {}) =>
  JSON.stringify({ format: 1, id, name, author, base, icons: "classic", colors, ...more });

const FOREST = file("forest", "Deep forest", "Marta", "dark", {
  window: "#14201a", bar: "#0c1510", surface: "#1a2a22", field: "#1d2f26", button: "#274034", text: "#e6f0e8", mutedText: "#9db5a5",
  border: "#4a6b5a", line: "#2c4236", accent: "#e0a030", info: "#7cc4e8", ok: "#58c98a",
});
const PAPER = file("paper", "Paper", "Studio Lento", "light", {
  window: "#efe8da", bar: "#e2d8c3", surface: "#f5f0e5", field: "#fbf8f1", button: "#f7f1e4", text: "#33291c", mutedText: "#6b5d48",
  border: "#bcab8c", line: "#d3c6ac", accent: "#a8482a", info: "#24618f", ok: "#3c7140",
});
const NIGHT = file("arcade", "Arcade at night, with a name that is as long", "An author with a very long name, who signs all of it", "dark", {
  window: "#1a1030", bar: "#120a24", surface: "#23163f", field: "#2a1b4a", button: "#38245f", text: "#f3ecff", mutedText: "#b5a3d8",
  border: "#6a4fa0", line: "#3d2a66", accent: "#ff3ea5", info: "#4fd8ff", ok: "#4be38a", glow: "#ff3ea5",
}, { icons: "line", details: { "row-selected-bg": "#3a1a55" } });
/** Text and window nearly the same. */
const MIST = file("mist", "Mist", "Somebody", "light", { window: "#d9dde2", text: "#c6ccd4", field: "#dfe3e8", button: "#dfe3e8" });

/** Every color wrong next to the others, yet it can be read. */
const CLASH = file("clash", "Clash", "Somebody", "dark", {
  window: "#ffe600", bar: "#ff00aa", surface: "#00c8ff", field: "#7cff00", button: "#ff7a00", text: "#1a0033", mutedText: "#5a0010",
  border: "#ff0000", line: "#0000ff", accent: "#00ff88", info: "#ffff00", ok: "#ff00ff", warning: "#ffee00", danger: "#00ffcc", glow: "#ffffff",
});

const mint = (change: Colors = {}, name = "Mint") =>
  file("mint", name, "Lea", "light", { window: "#e4f3ec", bar: "#cfe8dc", field: "#f5fbf8", button: "#f5fbf8", accent: "#0f766e", ...change });

function picks(kind: string | null): PickedTheme[] | null {
  const good = (name: string, text: string): PickedTheme => ({ name, text, problem: null });
  const partly = good("Mint.json", mint({ text: "red", border: "url(https://example.org/x)", line: "#12" }));
  const broken = good("Holiday photo.json", "{ this is not a theme");
  const newer = good("Future.json", '{"format": 9, "id": "future", "name": "Future"}');
  const big: PickedTheme = { name: "Huge.json", text: null, problem: "themeTooBig" };
  switch (kind) {
    case "cancel":
      return null;
    case "partly":
      return [partly];
    case "broken":
      return [broken];
    case "newer":
      return [newer];
    case "big":
      return [big];
    case "same":
      return [good("Deep forest.json", FOREST)];
    case "other":
      return [good("Deep forest.json", FOREST.replace("#14201a", "#0a2a14"))];
    case "several":
      return [broken, newer, big, partly];
    default:
      return [good("Mint.json", mint())];
  }
}

type Themes = Pick<Service, "userThemes" | "pickThemes" | "exportTheme" | "saveUserTheme" | "deleteUserTheme" | "setUnsaved" | "onCloseAsked">;

/** `inUse` is the choice of the mock: a change moves it as Rust does. */
export function mockThemes(choice: URLSearchParams, inUse: ThemeChoice): Themes {
  const files = new Map<string, string | null>();
  const add = (text: string) => files.set((JSON.parse(text) as { id: string }).id, text);
  if (choice.get("themes") === "many") [FOREST, PAPER, NIGHT].forEach(add);
  if (choice.get("themes") === "hard") [MIST, CLASH].forEach(add);
  if (choice.has("themes")) files.set("half-written", '{"format": 1, "id": "half').set("locked", null);
  const list = (): ThemeFile[] => [...files].map(([id, text]) => ({ id, text }));
  setUserThemes(list());

  const view = (): ThemesInUse => ({ theme: inUse.side, themeDark: inUse.dark, themeLight: inUse.light });
  const failing = () => {
    if (choice.has("themefail")) throw { code: "io", message: "the disk is full", details: ["C:\\Mock\\config\\themes"] };
  };
  const closing = new Set<() => void>();
  // The X of the window with a theme half made.
  Object.assign(window, { askToClose: () => closing.forEach((listener) => listener()) });

  return {
    userThemes: async () => list(),
    pickThemes: async () => picks(choice.get("pick")),
    exportTheme: async (_title, _kind, name) => `C:\\Users\\Player\\Documents\\${name}`,
    saveUserTheme: async (id, side, text) => {
      failing();
      files.set(id, text);
      const other = side === "dark" ? "light" : "dark";
      if (inUse[other] === id) {
        inUse[other] = other;
        inUse[side] = id;
        if (inUse.side === other) inUse.side = side;
      }
      return view();
    },
    deleteUserTheme: async (id) => {
      failing();
      files.delete(id);
      for (const side of ["dark", "light"] as const) if (inUse[side] === id) inUse[side] = side;
      return view();
    },
    setUnsaved: async () => {},
    onCloseAsked: async (listener) => {
      closing.add(listener);
      return () => closing.delete(listener);
    },
  };
}
