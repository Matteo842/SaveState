// layers.ts — what is drawn over the window: dialogs, menus, the language
// selector, the note being written. The controller works in the top one.

import { useEffect, type RefObject } from "react";

const layers: HTMLElement[] = [];
const listeners = new Set<() => void>();

export function topLayer(): HTMLElement | null {
  return layers.at(-1) ?? null;
}

/** Called after a layer opens or closes. */
export function onLayers(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function openLayer(element: HTMLElement): () => void {
  layers.push(element);
  for (const listener of listeners) listener();
  return () => {
    const at = layers.lastIndexOf(element);
    if (at >= 0) layers.splice(at, 1);
    for (const listener of listeners) listener();
  };
}

/** The element is a layer while it is on screen (and `open` is true). */
export function useLayer(element: RefObject<HTMLElement | null>, open = true) {
  useEffect(() => (open && element.current ? openLayer(element.current) : undefined), [element, open]);
}
