import { describe, expect, it } from "vitest";
import type { EmulatorGameView, EmulatorPlace } from "../api/types";
import { folderChoiceTexts, gamePages, otherName, rowName, translatedName } from "./EmulatorSelectionDialog";

const save = (label: string, user: string, lastSaved: number | null): EmulatorGameView => ({
  id: `0100000000010000_${label.replace(/ /g, "_")}`,
  name: `Super Mario Odyssey (${label})`,
  titleId: "0100000000010000",
  label,
  savePath: `C:\\appdata\\x\\${user}\\0100000000010000`,
  place: label.endsWith(" Folder") ? place({ name: label.replace(" Folder", "") }) : null,
  lastSaved,
});

const place = (more: Partial<EmulatorPlace>): EmulatorPlace => ({
  kind: "emulator",
  name: "Yuzu",
  profile: null,
  user: null,
  folder: null,
  ...more,
});

describe("emulator game list texts (3.x _folder_choices)", () => {
  it("marks the newest folder Latest and an empty one 'no save files'", () => {
    const newest = new Date(2026, 11, 14, 9, 5).getTime() / 1000;
    const older = new Date(2026, 10, 2, 18, 30).getTime() / 1000;
    expect(
      folderChoiceTexts([
        save("Yuzu Folder", "AAAAAAAAAAAA", newest),
        save("Citron Folder", "AAAAAAAAAAAA", older),
        save("Eden Folder", "AAAAAAAAAAAA", null),
      ]),
    ).toEqual([
      "Yuzu Folder — Latest — last saved 2026-12-14 09:05",
      "Citron Folder — last saved 2026-11-02 18:30",
      "Eden Folder — no save files",
    ]);
  });

  it("says which folder it is", () => {
    const texts = [
      place({ user: "97A1DAE8" }),
      place({ kind: "newer", name: "ShadPS4" }),
      place({ kind: "older", name: "ShadPS4" }),
      place({ name: "Xenia Canary", profile: 2 }),
      place({ name: "RPCS3", folder: "D:\\RPCS3 old" }),
      place({ kind: "named", name: "Mcd001.ps2" }),
    ].map((one) => folderChoiceTexts([{ ...save("", "A", null), place: one }])[0].replace(" — no save files", ""));
    expect(texts).toEqual([
      "Yuzu Folder · user 97A1DAE8",
      "New ShadPS4 folder",
      "Old ShadPS4 folder",
      "Xenia Canary Folder · profile 2",
      "RPCS3 Folder · D:\\RPCS3 old",
      "Mcd001.ps2",
    ]);
  });

  it("has another profile name for another folder of the game", () => {
    const ember = { ...save("", "A", null), name: "Ember" };
    const named = (more: Partial<EmulatorPlace>) => otherName({ ...ember, place: place(more) });
    expect(otherName({ ...ember, place: null })).toBe("");
    expect(named({ kind: "older", name: "ShadPS4" })).toBe("Ember (Old ShadPS4 folder)");
    // Never a whole path in a name.
    expect(named({ name: "RPCS3", folder: "D:\\Games\\RPCS3 old" })).toBe("Ember (RPCS3 Folder, RPCS3 old)");
    // The name has the folder already: only what it does not say.
    expect(otherName(save("Yuzu Folder", "A", null))).toBe("");
    expect(otherName({ ...save("Yuzu Folder", "A", null), place: place({ user: "97A1DAE8" }) })).toBe(
      "Super Mario Odyssey (Yuzu Folder) (user 97A1DAE8)",
    );
  });

  it("keeps the name when the label is not in it", () => {
    expect(translatedName(save("Yuzu Folder", "A", null))).toBe("Super Mario Odyssey (Yuzu Folder)");
    expect(translatedName({ ...save("Eden Folder", "A", null), name: "Super Mario Odyssey" })).toBe("Super Mario Odyssey");
  });
});

describe("two users of RPCS3 or shadPS4", () => {
  it("names the user in the row and in the profile", () => {
    const row = (label: string) => {
      const name = `Demon's Souls (${label})`;
      return { name, page: null, options: [{ ...save(label, "savedata", null), name }] };
    };
    expect(rowName(row("user 2"))).toBe("Demon's Souls (user 2)");
    expect(translatedName(row("Matteo").options[0])).toBe("Demon's Souls (Matteo)");
    // The same user in two folders: one row, still with the user.
    const two = row("user 2");
    expect(rowName({ ...two, options: [two.options[0], two.options[0]] })).toBe("Demon's Souls (user 2)   (2 folders)");
    // One folder of a game with a label: only the game, as 3.x.
    expect(rowName({ name: "Odyssey", page: null, options: [save("Yuzu Folder", "A", null)] })).toBe("Odyssey");
  });
});

describe("RetroArch cores and ares consoles", () => {
  const game = (name: string, page: string | null, folders = 1) => ({
    name,
    page,
    options: Array.from({ length: folders }, (_, index) => save("", String(index), null)),
  });

  it("groups the games by page, unsorted saves last", () => {
    const pages = gamePages([game("a", "RetroArch"), game("b", "Snes9x", 2), game("c", "mGBA"), game("d", "Snes9x")]);
    expect(pages.map((page) => [page.name, page.saves, page.games.map((one) => one.name).join("")])).toEqual([
      ["mGBA", 1, "c"],
      ["Snes9x", 3, "bd"],
      ["RetroArch", 1, "a"],
    ]);
  });

  it("keeps the single list for the other emulators", () => {
    expect(gamePages([game("a", null), game("b", null)])).toEqual([]);
  });
});
