// mockGames.ts — the pretended Steam, Minecraft, launchers, RetroArch and
// ares of the browser preview (see mock.ts). Chosen in the address:
//   ?steam=none|empty|one|many   Steam missing, no games, one account, 600 games
//   ?find=none|new|playnite      "Find Games": nothing new, the list of save
//                                folders never downloaded, Playnite open
//   ?minecraft=none              no Minecraft on this computer
// Dropped file names decide the rest: several files together, a name with
// "playnite" (600 games) or "heroic" (empty library), "retroarch", "ares".

import type { Service } from "./service";
import type { DropView, EmulatorGameGroup, FoundPath, GameItem, MinecraftSourceView, ProfileRow, SaveListView } from "./types";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const STEAM_NAMES = [
  "Ashen Workshop",
  "Brightwater Inn",
  "Clockwork Garden",
  "Copper Comet",
  "Deepwood Saga",
  "Hollow Lantern",
  "Paper Planets",
  "Sir Bartholomew's Extraordinarily Long Journey to the Edge of the World: Definitive Edition",
  "Tiny Harbor",
  "Windmill Wars",
];

function manyNames(first: string[], count: number): string[] {
  return Array.from({ length: count }, (_, index) => first[index] ?? `Library Game ${String(index + 1).padStart(3, "0")}`);
}

function found(name: string): FoundPath {
  // "Twin ...": games found in one folder; "Nested ...": in a folder inside it.
  const rest = /^twin/i.test(name) ? "\\Twin" : /^nested/i.test(name) ? "\\twin\\Slots" : `\\${name}`;
  return { path: `C:\\Users\\Player\\Saved Games${rest}`, prefix: "Saved Games", rest, score: 1250, hasSaves: true };
}

/** No saves found for every fourth name of the lists. */
function hasSaves(name: string): boolean {
  return name.length % 4 !== 0;
}

interface MockProfiles {
  rows: () => ProfileRow[];
  add: (name: string) => void;
}

type GameCalls = Pick<
  Service,
  | "findGames"
  | "saveList"
  | "updateSaveList"
  | "steamCloud"
  | "stopSteamCloud"
  | "steamAccounts"
  | "searchSteamGame"
  | "minecraftWorlds"
  | "analyzeGames"
  | "stopAnalysis"
  | "createProfiles"
>;

export function mockGames(choice: URLSearchParams, profiles: MockProfiles): GameCalls {
  const steam = choice.get("steam");
  const clouds = new Map<string, boolean | null>();
  const existing = (name: string) =>
    profiles.rows().some((row) => row.name === name) ? { name, path: `C:\\Users\\Player\\Documents\\${name}` } : null;
  const appIdOf = (index: number) => String(index % 2 ? 1_100_000 + index * 137 : 4000 + index * 10);
  const find = choice.get("find");
  let kept: SaveListView | null = find === "new" ? null : { games: 21_069, updated: 1_797_000_000 };
  const FOUND: [string | null, string[]][] = [
    ["Steam", steam === "many" ? manyNames(STEAM_NAMES, 600) : STEAM_NAMES],
    ["GOG", ["Paper Planets", "Tiny Harbor"]],
    // Every launcher at once: the longest row of categories.
    ...(find === "all" ? ["Epic Games", "Ubisoft Connect", "EA", "Xbox", "Heroic"].map((name): [string, string[]] => [name, [`${name} Quest`]]) : []),
    ["Playnite", ["Game", "Windmill Wars"]],
    [null, manyNames(["Aurora Drift", "Bitter Orchard", "Twin Peaks Golf"], 30)],
  ];
  let cloudRun = 0;
  let analysisRun = 0;

  return {
    findGames: async () => {
      await sleep(900);
      const groups = FOUND.filter(([launcher]) => (launcher !== null || kept) && !(find === "playnite" && launcher === "Playnite")).map(
        ([launcher, all]) => ({
          launcher,
          games: all.map((name, index) => {
            const isSteam = launcher === "Steam";
            const appId = isSteam ? appIdOf(index) : null;
            const profile = isSteam ? existing(name) : null;
            return {
              name,
              installDir: launcher && `D:\\Games\\${name}`,
              appId,
              // Two of three are in the list.
              found: !profile && (launcher === null || (kept && index % 3 !== 2)) ? found(name) : null,
              existing: profile,
              cloud: clouds.get(appId ?? "") ?? null,
            };
          }),
        }),
      );
      return { groups: find === "none" ? [] : groups, playniteLocked: find === "playnite", list: kept };
    },
    saveList: async () => kept,
    updateSaveList: async () => {
      await sleep(1500);
      if (choice.has("offline")) throw { code: "saveList", message: "no answer", details: [] };
      kept = { games: 21_084, updated: Math.floor(Date.now() / 1000) };
      return kept;
    },
    steamCloud: async (appIds, refresh, onStep) => {
      const mine = ++cloudRun;
      const asked = appIds.filter((id) => refresh || !clouds.has(id));
      for (const [done, appId] of asked.entries()) {
        if (mine !== cloudRun) return;
        onStep({ type: "asking", appId, done, total: asked.length });
        await sleep(250);
        if (mine !== cloudRun) return;
        const cloud = Number(appId) % 5 === 0 ? Number(appId) % 3 !== 0 : null;
        clouds.set(appId, cloud);
        onStep({ type: "answered", row: { appId, cloud, asked: true }, done: done + 1, total: asked.length });
      }
    },
    stopSteamCloud: async () => {
      cloudRun += 1;
    },
    steamAccounts: async () => [
      { id: "1001", name: "Player One", lastUsed: 1_797_000_000, recent: true },
      ...(steam === "one" ? [] : [{ id: "1002", name: "Little Sister", lastUsed: 1_790_000_000, recent: false }]),
    ],
    searchSteamGame: async (appId) => {
      await sleep(900);
      const name = STEAM_NAMES.find((_, index) => appIdOf(index) === appId);
      if (!name || !hasSaves(name)) return { status: "notFound" };
      const other: FoundPath = {
        path: `C:\\Users\\Player\\Documents\\${name}`,
        prefix: "Documents",
        rest: `\\${name}`,
        score: 640,
        hasSaves: false,
      };
      return { status: "found", paths: [found(name), other] };
    },
    minecraftWorlds: async (): Promise<MinecraftSourceView[]> => {
      if (choice.get("minecraft") === "none") return [];
      const world = (folder: string, name: string) => ({ folderName: folder, worldName: name, path: `${folder}\\${name}` });
      const vanilla = "C:\\Users\\Player\\AppData\\Roaming\\.minecraft\\saves";
      const prism = "C:\\Users\\Player\\AppData\\Roaming\\PrismLauncher\\instances\\Skyblock\\minecraft\\saves";
      return [
        { label: "Minecraft (Official Launcher)", launcher: "vanilla", saves: vanilla, worlds: [world(vanilla, "Cozy Valley"), world(vanilla, "Sky Island")] },
        { label: "Prism Launcher - Skyblock", launcher: "prism", saves: prism, worlds: [] },
      ];
    },
    analyzeGames: async (_source, list, onStep) => {
      const mine = ++analysisRun;
      // Four together, as batch.rs, each with its own time.
      const waiting = list.values();
      const search = async () => {
        for (const { id, name, path } of waiting) {
          if (mine !== analysisRun) return;
          onStep({ type: "started", id });
          await sleep(list.length > 50 ? 15 : 500 + (id % 4) * 200);
          if (mine !== analysisRun) return;
          onStep({ type: "finished", game: { id, found: hasSaves(name) ? found(name) : null, executable: null, installDir: path, existing: null } });
        }
      };
      await Promise.all([search(), search(), search(), search()]);
      return mine === analysisRun;
    },
    stopAnalysis: async () => {
      analysisRun += 1;
    },
    createProfiles: async (batch) => {
      const added: { id: string; name: string }[] = [];
      const updated: { id: string; name: string }[] = [];
      for (const profile of batch.profiles) {
        if (profile.replaces) {
          updated.push({ id: profile.replaces, name: profile.replaces });
          continue;
        }
        let name = profile.name;
        for (let copy = 2; existing(name); copy += 1) name = `${profile.name} (${copy})`;
        profiles.add(name);
        added.push({ id: name, name });
      }
      return { added, updated, failed: [] };
    },
  };
}

/** The games of a dropped RetroArch or ares, by core or console. */
function pagedGames(pages: Record<string, string[]>): EmulatorGameGroup[] {
  return Object.entries(pages).flatMap(([page, games]) =>
    games.map((game) => {
      const name = `${page} - ${game}`;
      return {
        name,
        page,
        options: [
          { id: `${page}/${game}`, name, titleId: "", label: "", savePath: `C:\\Mock\\saves\\${page}\\${game}.srm`, place: null, lastSaved: 1_796_000_000 },
        ],
      };
    }),
  );
}

/** What a drop of these files is, when this file knows it. */
export function mockGamesDrop(paths: string[], existing: (name: string) => boolean): DropView | null {
  const stem = (path: string) => path.replace(/^.*[\\/]/, "").replace(/\.[^.]*$/, "");
  const item = (name: string, path: string): GameItem => ({
    name,
    path,
    existing: existing(name) ? { name, path: `C:\\Users\\Player\\Documents\\${name}` } : null,
  });
  if (paths.length > 1) return { kind: "games", launcher: null, items: paths.map((path) => item(stem(path), path)) };
  const [file] = paths;
  const name = file ? stem(file) : "";
  if (/playnite/i.test(name)) {
    const items = manyNames(STEAM_NAMES, 600).map((game) => item(game, `D:\\Games\\${game}`));
    return { kind: "games", launcher: "Playnite", items };
  }
  if (/heroic/i.test(name)) return { kind: "message", code: "libraryEmpty", values: ["Heroic"] };
  // A name with "roms": it has a remembered ROM folder.
  const romFolder = /roms/i.test(name) ? "E:\\Collezione di giochi\\Vecchie console portatili\\Nintendo\\Game Boy e Game Boy Color" : null;
  const emulator = (key: string, title: string, games: EmulatorGameGroup[]): DropView => ({
    kind: "emulator",
    key,
    name: title,
    executable: file,
    games,
    target: file,
    asksRomFolder: true,
    romFolder,
  });
  if (/retroarch/i.test(name)) {
    return emulator(
      "retroarch",
      "RetroArch",
      pagedGames({ RetroArch: ["Loose Save"], Snes9x: ["Super Garden", "Star Courier"], mGBA: ["Pocket Knights"] }),
    );
  }
  if (romFolder && /sameboy/i.test(name)) {
    const games = pagedGames({ SameBoy: ["Pocket Knights", "Star Courier"] }).map((game) => ({ ...game, page: null }));
    return emulator("sameboy", "SameBoy", games);
  }
  if (/^ares$/i.test(name)) {
    return emulator("ares", "ares", pagedGames({ "Super Famicom": ["Super Garden"], "Nintendo 64": ["Cube Racer", "Moon Base"] }));
  }
  return null;
}
