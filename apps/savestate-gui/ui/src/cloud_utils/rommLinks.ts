// rommLinks.ts — which profiles have no game in RomM yet, and which game to
// propose. Pure functions, tested in rommLinks.test.ts.

import type { CloudLocalView, CloudSetupView, RommGamesView, RommPlatformRow } from "../api/types";

/** The linked folders; null when the cloud is not RomM, or is not set up. */
export function rommLinked(setup: CloudSetupView | null): ReadonlySet<string> | null {
  if (setup?.activeProvider !== "romm" || !setup.configured.includes("romm")) return null;
  return new Set(Object.keys(setup.rommLinks));
}

/** The name of the profile that has `folder`. */
export function profileOf(local: CloudLocalView | null, folder: string): string {
  return local?.profiles.find((profile) => !profile.isGroup && profile.folders.includes(folder))?.name ?? folder;
}

/** The saves of `folder` are of a console game. */
export function isEmulatorFolder(local: CloudLocalView | null, folder: string): boolean {
  return local?.profiles.some((profile) => !profile.isGroup && profile.emulator && profile.folders.includes(folder)) ?? false;
}

/** The key of a console in the list. */
export const keyOf = (row: RommPlatformRow): string => (row.id === null ? "new" : String(row.id));

/** The console selected at once: Windows for a PC game; which one an
 *  emulator game is of, only the user knows. */
export function consoleToSuggest(rows: RommPlatformRow[], emulator: boolean): string {
  const windows = rows.find((row) => row.windows);
  return windows && !emulator ? keyOf(windows) : "";
}

const wordsOf = (text: string) => text.toLowerCase().match(/[\p{L}\p{N}]+/gu)?.join(" ") ?? "";

/**
 * The row selected at once: the game linked now, or the only one with the
 * name that was searched. With the same game on two consoles the user picks.
 */
export function gameToSuggest(view: RommGamesView, folder: string, text: string): number | null {
  const now = view.games.find((game) => game.linkedTo === folder);
  if (now) return now.id;
  const same = view.games.filter((game) => wordsOf(game.name) === wordsOf(text));
  return same.length === 1 && same[0].linkedTo === null ? same[0].id : null;
}
