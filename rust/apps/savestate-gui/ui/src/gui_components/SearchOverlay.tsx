// SearchOverlay.tsx — "Searching..." over the whole window, for a drop, a
// Steam game or a ROM folder. The window below gets no clicks; Cancel, Esc
// or B on a controller stop the search (3.x had no way out: only the end).

import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView } from "../api/types";
import { tr } from "../common/i18n";
import { logLine } from "../common/log";
import { useLayer } from "../controller/layers";

/**
 * Runs `work` under the overlay. null = the user stopped it.
 * `job`: the service can stop it (`cancelJob`), and its answer is waited
 * for, so the next search does not find it still busy. The others are short
 * looks at one folder: their late answer is thrown away.
 */
export type RunSearch = <T>(what: string, work: () => Promise<T>, job?: boolean) => Promise<T | null>;

function SearchOverlay({ onCancel }: { onCancel: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useLayer(box);
  const latest = useRef(onCancel);
  useEffect(() => {
    latest.current = onCancel;
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopImmediatePropagation();
      latest.current();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  return (
    <div ref={box} className="drop-overlay visible blocking search-overlay" role="status">
      <span className="drop-overlay-text">{tr("Searching...")}</span>
      <div className="panel-buttons">
        <button type="button" className="panel-button" data-pad-key="B" onClick={onCancel}>
          {tr("Cancel")}
        </button>
      </div>
    </div>
  );
}

export function useSearch(service: Service): { overlay: ReactNode; searching: boolean; search: RunSearch } {
  const [cancel, setCancel] = useState<(() => void) | null>(null);
  const search = useCallback(
    async <T,>(what: string, work: () => Promise<T>, job = false): Promise<T | null> => {
      let stopped = false;
      let giveUp: (nothing: null) => void = () => {};
      const stop = () => {
        if (!stopped) logLine("info", `The user stopped the search: ${what}`);
        stopped = true;
        if (!job) giveUp(null);
        else service.cancelJob().catch((error) => logLine("error", `stop the search: ${asErrorView(error).message}`));
      };
      setCancel(() => stop);
      try {
        const answer = await Promise.race([work(), new Promise<null>((resolve) => (giveUp = resolve))]);
        // Found just before the service heard the stop: the user said no.
        return stopped ? null : answer;
      } finally {
        setCancel(null);
      }
    },
    [service],
  );
  return { overlay: cancel && <SearchOverlay onCancel={cancel} />, searching: cancel !== null, search };
}
