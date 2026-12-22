// ConsoleLog.tsx — the "Console Log" panel under the profile list and its
// button (3.x `log_dock_widget` and `toggle_log_button`). A click opens or
// closes the panel; holding the button for a second and a half switches
// developer mode, which writes more lines and shows the scores of the
// save-folder search. The lines come from the log of the program (ss-log),
// already without passwords; the page asks for the new ones only while the
// panel is open.

import { useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { LogLine } from "../api/types";
import { setDeveloperMode } from "../common/developer";
import { tr } from "../common/i18n";
import { CloseGlyph, Icon, LogFolderGlyph } from "./svg_icons";

const LONG_PRESS_MS = 1500;
const ASK_EVERY_MS = 400;
/** As the memory of ss-log. */
const MAX_LINES = 2000;
/** This near to the end counts as the end. */
const NEAR_END = 24;

const LEVELS = { debug: "DEBUG", info: "INFO", warning: "WARNING", error: "ERROR" } as const;

export function lineText(line: LogLine): string {
  return `${line.time} - ${LEVELS[line.level]} - ${line.text}`;
}

export function LogButton({ service, open, onToggle }: { service: Service; open: boolean; onToggle: () => void }) {
  const [developer, setDeveloper] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  /** The long press did its work: the click after it does nothing. */
  const held = useRef(false);
  useEffect(() => {
    let live = true;
    service.logLines(Number.MAX_SAFE_INTEGER).then(
      ({ detailed }) => {
        if (!live) return;
        setDeveloper(detailed);
        setDeveloperMode(detailed);
      },
      () => {},
    );
    return () => {
      live = false;
      clearTimeout(timer.current);
    };
  }, [service]);

  const release = () => clearTimeout(timer.current);
  const press = () => {
    held.current = false;
    release();
    timer.current = setTimeout(() => {
      held.current = true;
      const on = !developer;
      setDeveloper(on);
      setDeveloperMode(on);
      void service.setDeveloperMode(on).catch(() => {});
    }, LONG_PRESS_MS);
  };
  return (
    <button
      type="button"
      className="log-button"
      title={open ? tr("Hide Log") : tr("Show Log")}
      onPointerDown={(event) => event.button === 0 && press()}
      onPointerUp={release}
      onPointerLeave={release}
      onPointerCancel={release}
      onClick={() => {
        if (!held.current) onToggle();
        held.current = false;
      }}
    >
      <Icon name={developer ? "terminalDev" : "terminal"} size={20} />
    </button>
  );
}

export function ConsoleLog({ service, onClose }: { service: Service; onClose: () => void }) {
  const [lines, setLines] = useState<LogLine[]>([]);
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);

  useEffect(() => {
    let live = true;
    let last = 0;
    let timer: ReturnType<typeof setTimeout>;
    const ask = async () => {
      try {
        const { lines: fresh } = await service.logLines(last);
        if (live && fresh.length) {
          last = fresh[fresh.length - 1].number;
          setLines((shown) => [...shown, ...fresh].slice(-MAX_LINES));
        }
      } catch {
        // The next question may work.
      }
      if (live) timer = setTimeout(() => void ask(), ASK_EVERY_MS);
    };
    void ask();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [service]);

  // New lines stay in view, unless the user scrolled up to read.
  useEffect(() => {
    if (lines.length && atEnd.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [lines]);

  return (
    <section className="log-panel" aria-label={tr("Console Log")}>
      <div className="log-header">
        <span className="log-title">{tr("Console Log")}</span>
        <button
          type="button"
          className="log-close log-folder"
          title={tr("Open Log Folder")}
          aria-label={tr("Open Log Folder")}
          onClick={() => void service.openLogFolder().catch(() => {})}
        >
          <LogFolderGlyph size={14} />
        </button>
        <button type="button" className="log-close" title={tr("Hide Log")} aria-label={tr("Hide Log")} onClick={onClose}>
          <CloseGlyph size={10} />
        </button>
      </div>
      <div
        ref={box}
        className="log-lines"
        data-pad-scroll
        tabIndex={0}
        onScroll={(event) => {
          const { scrollTop, scrollHeight, clientHeight } = event.currentTarget;
          atEnd.current = scrollHeight - scrollTop - clientHeight < NEAR_END;
        }}
      >
        {lines.map((line) => (
          <div key={line.number} className={`log-line ${line.level}`}>
            {lineText(line)}
          </div>
        ))}
      </div>
    </section>
  );
}
