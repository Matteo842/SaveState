import { expect, it } from "vitest";
import type { CloudLocalView, CloudSetupView, RommGameRow } from "../api/types";
import { consoleToSuggest, gameToSuggest, isEmulatorFolder, profileOf, rommLinked } from "./rommLinks";

const game = (id: number, name: string, linkedTo: string | null = null): RommGameRow => ({ id, name, platform: "GBA", file: `${name}.gba`, linkedTo });
const view = (...games: RommGameRow[]) => ({ games, total: games.length });

it("knows the links only when RomM is the cloud", () => {
  const setup = (activeProvider: string, configured: string[]) =>
    ({ activeProvider, configured, rommLinks: { Alpha: 7 } }) as unknown as CloudSetupView;
  expect(rommLinked(null)).toBeNull();
  expect(rommLinked(setup("ftp", ["ftp", "romm"]))).toBeNull();
  expect(rommLinked(setup("romm", []))).toBeNull();
  expect(rommLinked(setup("romm", ["romm"]))).toEqual(new Set(["Alpha"]));
});

it("shows the name of the profile, not of its folder nor of its group", () => {
  const local = {
    profiles: [
      { name: "Pack", folders: ["Beta_"], isGroup: true },
      { name: "Beta:", folders: ["Beta_"], isGroup: false },
    ],
  } as unknown as CloudLocalView;
  expect(profileOf(local, "Beta_")).toBe("Beta:");
  expect(profileOf(local, "Other")).toBe("Other");
  expect(profileOf(null, "Beta_")).toBe("Beta_");
});

it("proposes Windows for a PC game only", () => {
  const local = {
    profiles: [
      { name: "Pack", folders: ["Tidal", "Celeste"], isGroup: true, emulator: false },
      { name: "Tidal", folders: ["Tidal"], isGroup: false, emulator: true },
      { name: "Celeste", folders: ["Celeste"], isGroup: false, emulator: false },
    ],
  } as unknown as CloudLocalView;
  expect([isEmulatorFolder(local, "Tidal"), isEmulatorFolder(local, "Celeste"), isEmulatorFolder(null, "Tidal")]).toEqual([true, false, false]);
  const rows = [
    { id: 3, name: "Game Boy Advance", windows: false },
    { id: null, name: "PC (Windows)", windows: true },
  ];
  expect(consoleToSuggest(rows, false)).toBe("new");
  expect(consoleToSuggest(rows, true)).toBe("");
  expect(consoleToSuggest([], false)).toBe("");
});

it("proposes a game only when there is no doubt", () => {
  expect(gameToSuggest(view(game(1, "Metroid: Fusion"), game(2, "Metroid")), "M", "metroid fusion")).toBe(1);
  expect(gameToSuggest(view(game(1, "Metroid"), game(2, "Metroid")), "M", "Metroid")).toBeNull();
  expect(gameToSuggest(view(game(1, "Metroid", "Other")), "M", "Metroid")).toBeNull();
  expect(gameToSuggest(view(game(1, "Metroid"), game(2, "Zelda", "M")), "M", "Metroid")).toBe(2);
  expect(gameToSuggest(view(game(1, "Zelda")), "M", "Metroid")).toBeNull();
});
