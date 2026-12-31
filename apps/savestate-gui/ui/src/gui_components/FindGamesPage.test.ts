// @vitest-environment happy-dom
// "Find Games": which rows there are after the search and in each category,
// and which ones become profiles.

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Service } from "../api/service";
import type { AnalysisStep, ExistingProfile, FoundGamesView, FoundGameView, FoundPath, GameAnalyzed } from "../api/types";
import { FindGamesPage, oneForEachFolder, rowsOf, rowsShown, withResult } from "./FindGamesPage";
import { accountText, changesFolder, withoutAccountSaves } from "./FindGamesSteam";
import type { GameWithFolder } from "./MultiProfileDialog";

const at = (path: string, hasSaves: boolean | null = true): FoundPath => ({ path, prefix: "", rest: path, score: 0, hasSaves });
const game = (name: string, folder: string | null, installed = true): FoundGameView => ({
  name,
  installDir: installed ? `D:\\Games\\${name}` : null,
  appId: null,
  found: folder ? at(folder) : null,
  existing: null,
  cloud: null,
});
const STEAM_GAMES = [
  { ...game("Unlisted", null), appId: "20" },
  { ...game("Mine", null), appId: "30", existing: { name: "Mine", path: "C:\\Saves\\Mine" } },
];
const VIEW: FoundGamesView = {
  groups: [
    { launcher: "Steam", games: [game("Harbor", "C:\\Saves\\Harbor"), game("Unlisted", null)] },
    { launcher: "Playnite", games: [game("Game", null), game("Harbor copy", "c:\\saves\\harbor\\")] },
    { launcher: null, games: [game("Storyteller", "C:\\Saves\\Story", false), game("Old one", "C:\\Saves\\Old", false)] },
  ],
  playniteLocked: false,
  list: { games: 5, updated: 0 },
};
const result = (id: number, folder: string | null, existing = false): GameAnalyzed => ({
  id,
  found: folder ? at(folder) : null,
  executable: null,
  installDir: null,
  existing: existing ? { name: "Mine", path: folder ?? "" } : null,
});
const names = (rows: { name: string }[]) => rows.map(({ name }) => name);

describe("the rows of Find Games", () => {
  it("lose a game whose saves have a profile already", () => {
    const rows = withResult(rowsOf(VIEW), result(2, "C:\\Saves\\Mine", true));
    expect(names(rows)).not.toContain("Game");
  });

  it("have one row for a game found by its launcher and by its saves", () => {
    // Playnite calls it like its program: the list has the real name.
    const rows = withResult(rowsOf(VIEW), result(2, "C:\\Saves\\Story\\slot"));
    expect(names(rows)).toEqual(["Harbor", "Unlisted", "Storyteller", "Harbor copy", "Old one"]);
    expect(rows[2].launcher).toBe("Playnite");
    // Steam knows the name of its games.
    expect(names(withResult(rowsOf(VIEW), result(1, "C:\\Saves\\Story")))).toEqual(["Harbor", "Unlisted", "Game", "Harbor copy", "Old one"]);
  });

  it("keep the tick of a game that turns out to be in a launcher", () => {
    const rows = rowsOf(VIEW).map((row) => ({ ...row, ticked: row.name === "Storyteller" }));
    const after = withResult(rows, result(2, "C:\\Saves\\Story"));
    expect(after.filter(({ ticked }) => ticked).map(({ launcher }) => launcher)).toEqual(["Playnite"]);
  });

  it("are one for each folder when all are ticked", () => {
    expect(names(oneForEachFolder(rowsOf(VIEW)))).toEqual(["Harbor", "Storyteller", "Old one"]);
  });

  it("show the games with a profile only in the category of Steam", () => {
    const rows = rowsOf({ ...VIEW, groups: [{ launcher: "Steam", games: STEAM_GAMES }, ...VIEW.groups.slice(1)] });
    expect(names(rowsShown(rows, "all", ""))).not.toContain("Mine");
    expect(names(rowsShown(rows, { launcher: "Steam" }, ""))).toEqual(["Mine", "Unlisted"]);
    expect(names(rowsShown(rows, { launcher: "Steam" }, "20"))).toEqual(["Unlisted"]);
    expect(names(rowsShown(rows, "all", " HARBOR "))).toEqual(["Harbor copy"]);
    // The search finds a profile for a Steam game: it stays, with its profile.
    const after = withResult(rows, result(0, "C:\\Saves\\Mine", true));
    expect(rowsShown(after, { launcher: "Steam" }, "").map(({ existing }) => existing?.name)).toEqual(["Mine", "Mine"]);
  });
});

describe("the Steam accounts", () => {
  it("show the recent mark and the last use, as 3.x", () => {
    const lastUsed = new Date(2026, 11, 5, 9, 7).getTime() / 1000;
    expect(accountText({ id: "1", name: "Player", lastUsed, recent: true })).toBe("Player (Recent) [05/12/2026 09:07]");
    expect(accountText({ id: "2", name: "Sister", lastUsed: null, recent: false })).toBe("Sister");
  });

  it("take away only the folders of the account of before", () => {
    expect(withoutAccountSaves(game("A", "d:\\steam\\userdata\\123\\10\\remote")).found).toBeNull();
    expect(withoutAccountSaves(game("B", "C:\\ProgramData\\Steam\\Peggle\\userdata")).found).not.toBeNull();
  });

  it("change only the folders of the accounts", () => {
    const listed = game("A", "C:\\ProgramData\\Steam\\Peggle\\userdata");
    expect(changesFolder(listed, at("C:\\ProgramData\\PopCap Games\\Peggle"))).toBe(false);
    expect(changesFolder(listed, at("d:/steam/userdata/456/10/remote"))).toBe(true);
    expect(changesFolder(game("B", null), at("C:\\Saves\\B"))).toBe(true);
  });
});

describe("the Find Games page", () => {
  let root: Root;
  const saved: GameWithFolder[][] = [];
  const ends: boolean[] = [];
  const box = (name: string) =>
    [...document.querySelectorAll("label")].find((label) => label.textContent?.startsWith(name))?.querySelector("input") as HTMLInputElement;
  const button = (name: string) => [...document.querySelectorAll("button")].find((one) => one.textContent === name) as HTMLButtonElement;
  const press = (element: HTMLElement) => act(async () => element.click());
  const open = async (service: Partial<Service>, configure: (game: FoundGameView, account: string | null) => Promise<ExistingProfile | null> = async () => null) => {
    const props = {
      service: { stopAnalysis: async () => undefined, analyzeGames: async () => true, ...service } as Service,
      ask: async () => null,
      save: async (games: GameWithFolder[]) => {
        saved.push(games);
        return true;
      },
      configure,
      onSearching: () => undefined,
      onDone: (end: boolean) => void ends.push(end),
    };
    await act(async () => root.render(createElement(FindGamesPage, props)));
  };

  beforeEach(() => {
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
    document.body.innerHTML = "<div id=root></div>";
    root = createRoot(document.querySelector("#root")!);
    saved.length = 0;
    ends.length = 0;
  });
  afterEach(async () => {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  });

  it("searches by itself and adds only the ticked games", async () => {
    const searched: string[] = [];
    await open({
      findGames: async () => VIEW,
      steamCloud: async () => undefined,
      stopSteamCloud: async () => undefined,
      steamAccounts: async () => [],
      analyzeGames: async (_source, games, onStep: (step: AnalysisStep) => void) => {
        searched.push(...names(games));
        onStep({ type: "finished", game: result(1, "C:\\Saves\\Unlisted") });
        onStep({ type: "finished", game: result(2, null) });
        return true;
      },
    });
    expect(searched).toEqual(["Unlisted", "Game"]);
    expect(box("Game").disabled).toBe(true);
    // No game starts with the tick.
    expect(button("Add 0 profiles").disabled).toBe(true);
    await press(button("Steam"));
    expect(document.body.textContent).not.toContain("Storyteller");
    await press(box("Harbor"));
    expect(button("Steam(1)")).toBeDefined();
    // The whole category, then one of its games less.
    await press(button("From saves"));
    await press(box("Select all games"));
    await press(box("Old one"));
    expect(button("From saves(1)")).toBeDefined();
    expect(button("All(2)")).toBeDefined();
    await press(button("Add 2 profiles"));
    expect(saved.map((games) => games.map(({ game: { name }, folder }) => [name, folder]))).toEqual([
      [
        ["Harbor", "C:\\Saves\\Harbor"],
        ["Storyteller", "C:\\Saves\\Story"],
      ],
    ]);
    expect(ends).toEqual([true]);
  });

  it("does in the category of Steam what Manage Steam did", async () => {
    const asked: string[][] = [];
    const sources: unknown[] = [];
    const configured: (string | null)[][] = [];
    await open(
      {
        findGames: async () => ({ ...VIEW, groups: [{ launcher: "Steam", games: STEAM_GAMES }] }),
        analyzeGames: async (source, games) => {
          sources.push(source, names(games));
          return true;
        },
        steamCloud: async (appIds, _refresh, onStep) => {
          asked.push(appIds);
          onStep({ type: "answered", row: { appId: "20", cloud: true, asked: true }, done: 1, total: 1 });
        },
        stopSteamCloud: async () => undefined,
        steamAccounts: async () => [
          { id: "1", name: "Player", lastUsed: null, recent: true },
          { id: "2", name: "Sister", lastUsed: null, recent: false },
        ],
      },
      async ({ name }, account) => {
        configured.push([name, account]);
        return { name, path: "C:\\Saves\\Chosen" };
      },
    );
    // The store is asked only when the category opens.
    expect(asked).toEqual([]);
    await press(button("Steam"));
    expect(asked).toEqual([["20", "30"]]);
    expect(document.querySelectorAll('[aria-label="Steam Cloud Saves: Yes"]').length).toBe(1);

    const accounts = document.querySelector("select")!;
    await act(async () => {
      accounts.value = "2";
      accounts.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(sources).toEqual([{ kind: "installed" }, ["Unlisted"], { kind: "steam", account: "2" }, ["Unlisted"]]);

    // A game without a folder: chosen by hand, then it has a profile.
    await press(button("(No path found)"));
    expect(configured).toEqual([["Unlisted", "2"]]);
    expect([...document.querySelectorAll("button")].filter((one) => one.textContent === "Already has a profile").length).toBe(2);
    expect(document.body.textContent).toContain("No new games found");
  });

  it("asks for the list only when there is none, and searches again with it", async () => {
    let list = 0;
    await open({
      findGames: async () => (list ? VIEW : { ...VIEW, groups: [], list: null }),
      updateSaveList: async () => {
        list += 1;
        return { games: 5, updated: 0 };
      },
    });
    expect(document.body.textContent).toContain("No new games found");
    expect(list).toBe(0);
    await press(button("Download the list"));
    expect(list).toBe(1);
    expect(button("Download the list")).toBeUndefined();
    expect(document.body.textContent).toContain("6 new games on this PC");
  });
});
