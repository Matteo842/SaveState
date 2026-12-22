import { describe, expect, it } from "vitest";
import type { BatchSaved, FoundPath, GameAnalyzed } from "../api/types";
import { gamesWithFolder, type GameWithFolder, type ListedGame, pathParts, progressText } from "./MultiProfileDialog";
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
