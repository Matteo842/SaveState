// firstDrawing.ts — what the page waits for before the window appears, so
// that it appears complete: the rows of the list with their backups, and the
// pictures in view. Nothing holds the window for long: what is slower comes
// later, in the place already kept for it.

import type { Service } from "../api/service";
import type { ProfileRow } from "../api/types";

/** Counting the backups on a slow disk takes seconds: after this the list is
 *  drawn without the counts. */
export const LIST_WAIT_MS = 400;
/** The icon of a game is read from its program the first time. */
export const PICTURES_WAIT_MS = 400;
/** The page is drawn in some milliseconds, where a hidden window is drawn. */
export const PAINT_WAIT_MS = 250;

/** The rows the Home starts with. */
export interface FirstList {
  rows: ProfileRow[];
  /** `rows` have no backup counts yet: these will. */
  counted: Promise<ProfileRow[]> | null;
}

function later(millis: number): Promise<null> {
  return new Promise((resolve) => setTimeout(() => resolve(null), millis));
}

/** The list for the first drawing. `asked`: the answer of `listProfiles`,
 *  when it was asked for already. */
export async function readFirstList(service: Service, asked = service.listProfiles()): Promise<FirstList> {
  const rows = await Promise.race([asked, later(LIST_WAIT_MS)]);
  if (rows) return { rows, counted: null };
  return { rows: await service.listProfiles(true), counted: asked };
}

let hiddenIsDrawn = true;

/** Waits until the page is drawn. On Linux WebKit draws nothing while the
 *  window is hidden, and the window waits for this to appear: after
 *  `PAINT_WAIT_MS` it appears anyway, and nobody waits a second time. */
export async function painted(): Promise<void> {
  if (!hiddenIsDrawn) return;
  const drawn = new Promise<true>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))));
  hiddenIsDrawn = (await Promise.race([drawn, later(PAINT_WAIT_MS)])) === true;
}

/** Waits for the pictures in view. A picture that cannot be read counts as
 *  ready: its place stays empty. */
export async function picturesInView(waitMs = PICTURES_WAIT_MS): Promise<{ ready: number; all: number }> {
  const pictures = [...document.querySelectorAll("img")].filter((picture) => {
    const { top, bottom } = picture.getBoundingClientRect();
    return bottom > 0 && top < window.innerHeight;
  });
  let ready = 0;
  const each = pictures.map(async (picture) => {
    await picture.decode().catch(() => {});
    ready += 1;
  });
  await Promise.race([Promise.all(each), later(waitMs)]);
  return { ready, all: pictures.length };
}
