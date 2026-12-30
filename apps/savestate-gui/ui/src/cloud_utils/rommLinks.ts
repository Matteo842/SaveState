// rommLinks.ts — which profiles have no game in RomM yet, and which game to
// propose. Pure functions, tested in rommLinks.test.ts.

import type { CloudLocalView, CloudSetupView, RommGamesView } from "../api/types";

/** The linked folders; null when the cloud is not RomM, or is not set up. */
export function rommLinked(setup: CloudSetupView | null): ReadonlySet<string> | null {
  if (setup?.activeProvider !== "romm" || !setup.configured.includes("romm")) return null;
  return new Set(Object.keys(setup.rommLinks));
}

/** The name of the profile that has `folder`. */
export function profileOf(local: CloudLocalView | null, folder: string): string {
  return local?.profiles.find((profile) => !profile.isGroup && profile.folders.includes(folder))?.name ?? folder;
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
