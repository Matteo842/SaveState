// capture.ts — the buttons of a new shortcut: everything that was down
// together, taken when all of it is released.

import { MAX_SHORTCUT_BUTTONS } from "./model";

export interface Capture {
  buttons: string[];
  done: boolean;
  /** The press that opened the capture (A on "Assign") is still down. */
  waiting: boolean;
}

export function newCapture(waiting: boolean): Capture {
  return { buttons: [], done: false, waiting };
}

/** `down`: every button that is down now. */
export function nextCapture(now: Capture, down: string[]): Capture {
  if (now.done) return now;
  if (down.length === 0) return { buttons: now.buttons, done: now.buttons.length > 0, waiting: false };
  if (now.waiting) return now;
  const all = [...new Set([...now.buttons, ...down])];
  // More than three: not a shortcut, again from the start.
  if (all.length > MAX_SHORTCUT_BUTTONS) return newCapture(true);
  return { buttons: all, done: false, waiting: false };
}
