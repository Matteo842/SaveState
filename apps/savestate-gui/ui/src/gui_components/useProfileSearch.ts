// useProfileSearch.ts — the search of the Home (3.x
// `_handle_main_search_key_event`): the field is hidden, typing opens it with
// that character, and it goes away when its text becomes empty. Ctrl+F opens
// it empty, Esc closes it (decision 8 in 08-ui-ux.md).

import { useCallback, useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { typedCharacter } from "../dialogs/Dialog";

interface Options {
  /** Something over the Home, or in its place, has the keyboard. */
  covered: boolean;
  /** Without profiles there is nothing to search by typing. */
  hasProfiles: boolean;
}

export function useProfileSearch({ covered, hasProfiles }: Options) {
  /** null = the field is hidden. */
  const [search, setSearch] = useState<string | null>(null);
  const box = useRef<HTMLInputElement>(null);
  const close = useCallback(() => setSearch(null), []);
  /** The user wrote in the field: with nothing left it goes away. */
  const write = useCallback((text: string) => setSearch(text || null), []);

  useEffect(() => {
    if (covered) return;
    const open = (event: KeyboardEvent, typed: string) => {
      event.preventDefault();
      // Drawn and focused before the next key, which then goes in the field
      // by itself: fast typing loses nothing.
      flushSync(() => setSearch((now) => (now ?? "") + typed));
      const field = box.current;
      field?.focus();
      field?.setSelectionRange(field.value.length, field.value.length);
    };
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") open(event, "");
      else if (event.key === "Escape") setSearch(null);
      else if (hasProfiles && typedCharacter(event)) open(event, event.key);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [covered, hasProfiles]);

  // The field took the focus away with it: back to the list, for the arrows.
  const wasOpen = useRef(false);
  useEffect(() => {
    const closed = wasOpen.current && search === null;
    wasOpen.current = search !== null;
    if (closed && !covered && document.activeElement === document.body) {
      document.querySelector<HTMLElement>(".profile-table")?.focus({ preventScroll: true });
    }
  }, [search, covered]);

  return { search, box, write, close };
}
