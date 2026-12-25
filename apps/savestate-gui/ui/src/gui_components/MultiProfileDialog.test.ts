import { describe, expect, it } from "vitest";
import type { BatchSaved, FoundPath, GameAnalyzed } from "../api/types";
import { pathParts } from "../common/format";
import { gamesWithFolder, type GameWithFolder, type ListedGame, neighboursText, progressText, sharedFolders } from "./MultiProfileDialog";
import { notSavedLines, profilesToChange } from "./ProfileCreationManager";
import { samePath } from "./SavePathSelectionDialog";

const listed = (id: number, name: string, path?: string): ListedGame => ({
  id,
  name,
  path: `D:\\Games\\${name}`,
  appId: null,
  existing: path ? { name, path } : null,
});
const folder = (path: string): FoundPath => ({ path, prefix: "", rest: path, score: 1, hasSaves: true });
const result = (id: number, path: string | null): [number, GameAnalyzed] => [
  id,
  { id, found: path ? folder(path) : null, executable: null, installDir: `D:\\Games\\${id}` },
];

describe("Manage Profiles list", () => {
  // 3.x saved the text "(No path found)" as the save folder when the
  // window was not in English.
  it("differs_from_3x_a_game_without_a_folder_is_never_added", () => {
    const games = [listed(0, "Comet"), listed(1, "Harbor"), listed(2, "Saga")];
    const ready = gamesWithFolder(games, new Map([result(0, "C:\\Saves\\Comet"), result(1, null)]));
    expect(ready).toEqual([{ game: games[0], folder: "C:\\Saves\\Comet", executable: null, installDir: "D:\\Games\\0" }]);
  });

  it("ignores the result of a removed game", () => {
    expect(gamesWithFolder([listed(1, "Harbor")], new Map([result(0, "C:\\Saves\\Comet")]))).toEqual([]);
  });

  it("writes the progress as Qt's format", () => {
    expect(progressText(2, 3)).toBe("2/3 file processed (66%)");
    expect(progressText(0, 0)).toBe("0/0 file processed (0%)");
  });

  // 3.x gave the profile the new folder without a word.
  it("differs_from_3x_asks_only_for_profiles_whose_folder_changes", () => {
    const ready = (game: ListedGame, path: string): GameWithFolder => ({ game, folder: path, executable: null, installDir: null });
    const same = ready(listed(0, "Comet", "C:/Saves/Comet/"), "c:\\saves\\comet");
    const changed = ready(listed(1, "Harbor", "C:\\Old\\Harbor"), "C:\\Saves\\Harbor");
    const fresh = ready(listed(2, "Saga"), "C:\\Saves\\Saga");
    expect(profilesToChange([same, changed, fresh])).toEqual([changed]);
  });

  it("compares folders as Windows does", () => {
    expect(samePath("C:\\Saves\\Game", "c:/saves//game/")).toBe(true);
    expect(samePath("C:\\Saves\\Game", "C:\\Saves\\Game 2")).toBe(false);
  });

  describe("games in the same folder", () => {
    const inFolder = (id: number, name: string, path: string): GameWithFolder => ({
      game: listed(id, name),
      folder: path,
      executable: null,
      installDir: null,
    });

    it("compares the folders as Windows does", () => {
      const ready = [
        inFolder(0, "Comet", "C:\\Saves\\Shared"),
        inFolder(1, "Harbor", "c:/saves//SHARED/"),
        inFolder(2, "Saga", "C:\\Saves\\Shared 2"),
      ];
      const shared = sharedFolders(ready);
      expect(shared.get(0)).toEqual({ same: ["Harbor"], above: [], below: [] });
      expect(shared.get(1)).toEqual({ same: ["Comet"], above: [], below: [] });
      expect(shared.has(2)).toBe(false);
    });

    // The backup of the outer one holds the inner one, and its restore writes over it.
    it("counts a folder inside the one of another game", () => {
      const shared = sharedFolders([
        inFolder(0, "Suite", "D:\\My Games\\"),
        inFolder(1, "Comet", "d:\\my games\\Comet\\Saves"),
        inFolder(2, "Harbor", "D:\\My Games Too"),
      ]);
      expect(shared.get(0)).toEqual({ same: [], above: [], below: ["Comet"] });
      expect(shared.get(1)).toEqual({ same: [], above: ["Suite"], below: [] });
      expect(shared.has(2)).toBe(false);
    });

    it("follows the folder of the row and the rows that stay", () => {
      const comet = inFolder(0, "Comet", "C:\\Saves");
      const harbor = inFolder(1, "Harbor", "C:\\Saves");
      expect(sharedFolders([comet, harbor]).size).toBe(2);
      expect(sharedFolders([comet, { ...harbor, folder: "C:\\Other" }]).size).toBe(0);
      expect(sharedFolders([comet]).size).toBe(0);
    });

    it("names the other games, a few of them", () => {
      const text = neighboursText({ same: ["Comet"], above: [], below: ["A", "B", "C", "D", "E", "F", "G"] });
      expect(text).toBe(
        "Check this folder: it is also the folder of Comet.\nCheck this folder: it also holds the folder of A, B, C, D, E and 2 more.",
      );
    });

    it("is quick with a whole library", () => {
      const ready = Array.from({ length: 2000 }, (_, id) => inFolder(id, `Game ${id}`, `C:\\Users\\Me\\Saves\\Game ${id}`));
      const start = performance.now();
      for (let turn = 0; turn < 10; turn += 1) expect(sharedFolders(ready).size).toBe(0);
      expect(performance.now() - start).toBeLessThan(2000);
    });
  });

  it("says which profile was not saved and its folder", () => {
    const failed: BatchSaved["failed"] = [
      { name: "Comet", error: { code: "pathNotFound", message: "not found", details: ["C:\\Gone"] } },
      { name: "Saga", error: { code: "pathEmpty", message: "empty", details: [] } },
    ];
    expect(notSavedLines(failed)).toEqual([
      "• Comet: This path does not exist.<br>C:\\Gone",
      "• Saga: The path is empty. Choose a folder.",
    ]);
  });

  it("shortens a long path from its beginning", () => {
    expect(pathParts("C:\\Users\\Me\\AppData\\Comet\\Saves")).toEqual(["C:\\Users\\Me\\AppData\\", "Comet\\Saves"]);
    expect(pathParts("D:\\Saves")).toEqual(["", "D:\\Saves"]);
  });
});
