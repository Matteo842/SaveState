import { describe, expect, it } from "vitest";
import type { SteamGameRow } from "../api/types";
import { accountText, configureText, findGames, gamesToConfigure } from "./SteamDialog";

const game = (appId: string, name: string): SteamGameRow => ({ appId, name, installDir: `D:\\Steam\\${name}`, cloud: null, existing: null });
const games = [game("10", "Ashen Workshop"), game("20", "Copper Comet"), game("310", "Tiny Harbor")];

describe("Steam window", () => {
  it("searches the name and the AppID", () => {
    expect(findGames(games, " comet ").map((one) => one.appId)).toEqual(["20"]);
    expect(findGames(games, "10").map((one) => one.appId)).toEqual(["10", "310"]);
    expect(findGames(games, "")).toBe(games);
  });

  it("configures the checked games, else the selected one", () => {
    expect(gamesToConfigure(games, new Set(["310", "10"]), "20").map((one) => one.appId)).toEqual(["10", "310"]);
    expect(gamesToConfigure(games, new Set(), "20").map((one) => one.appId)).toEqual(["20"]);
    expect(gamesToConfigure(games, new Set(), null)).toEqual([]);
  });

  it("writes how many games are checked on the button", () => {
    expect([0, 1, 12].map(configureText)).toEqual(["Configure Selected Profile", "Configure Selected (1)", "Configure Selected (12)"]);
  });

  it("shows the account as 3.x: recent mark and last use", () => {
    const lastUsed = new Date(2026, 11, 5, 9, 7).getTime() / 1000;
    expect(accountText({ id: "1", name: "Player", lastUsed, recent: true })).toBe("Player (Recent) [05/12/2026 09:07]");
    expect(accountText({ id: "2", name: "Sister", lastUsed: null, recent: false })).toBe("Sister");
  });
});
