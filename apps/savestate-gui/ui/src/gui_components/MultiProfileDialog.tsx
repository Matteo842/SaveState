// MultiProfileDialog.tsx — "Manage Profiles": several games at once (3.x
// gui_components/multi_profile_dialog.py). One list for files dropped
// together, a launcher's library and the games checked in the Steam window.
// 3.x opened a window with high cards; here it is a page in place of the
// Home, one line for each game, so that a library can be looked through.
//
// Three phases: the list (remove what is not wanted), the search (results
// come one by one, Cancel stops it and creates nothing), the result ("Add
// N profiles", only the games with a folder). Scores are shown only in the
// 3.x developer mode, which 4.0 does not have yet.

import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { ExistingProfile, FoundPath, GameAnalyzed, GameSource } from "../api/types";
import { asErrorView } from "../api/types";
import { errorBox } from "../common/errors";
import { folderKey, pathParts } from "../common/format";
import { tr, trn } from "../common/i18n";
import { logLine } from "../common/log";
import { topLayer } from "../controller/layers";
import { type MessageOptions, typedCharacter } from "../dialogs/Dialog";
import { TrashIcon, WarningGlyph } from "./svg_icons";

/** One line of the list. */
export interface ListedGame {
  /** Its number in the list, for the search. */
  id: number;
  name: string;
  path: string;
  appId: string | null;
  existing: ExistingProfile | null;
}

/** A game with the folder to save. */
export interface GameWithFolder {
  game: ListedGame;
  folder: string;
  executable: string | null;
  installDir: string | null;
}

type Phase = "ready" | "searching" | "done";
type Results = ReadonlyMap<number, GameAnalyzed>;

/** The games that become profiles: never one without a folder. */
export function gamesWithFolder(games: ListedGame[], results: Results): GameWithFolder[] {
  return games.flatMap((game) => {
    const result = results.get(game.id);
    if (!result?.found) return [];
    return [{ game, folder: result.found.path, executable: result.executable, installDir: result.installDir }];
  });
}

/** The other games of the list whose folder has to do with this one's. */
export interface FolderNeighbours {
  /** The very same folder. */
  same: string[];
  /** Their folder holds this one. */
  above: string[];
  /** Their folder is inside this one. */
  below: string[];
}

/**
 * The games of the list that end up in the same folder, by their number:
 * usually a wrong find for one of them. It only informs.
 *
 * A folder inside another one counts too: the backup of the outer game holds
 * the saves of the inner one and its restore writes over them, and the engine
 * treats the two as the same save elsewhere (`known_saves` in ss-service).
 */
export function sharedFolders(ready: GameWithFolder[]): Map<number, FolderNeighbours> {
  const byFolder = new Map<string, GameWithFolder[]>();
  for (const one of ready) {
    const key = folderKey(one.folder);
    byFolder.set(key, [...(byFolder.get(key) ?? []), one]);
  }
  const shared = new Map<number, FolderNeighbours>();
  const of = ({ game }: GameWithFolder) => {
    const now = shared.get(game.id) ?? { same: [], above: [], below: [] };
    shared.set(game.id, now);
    return now;
  };
  for (const [key, here] of byFolder) {
    if (here.length > 1) {
      for (const one of here) of(one).same = here.filter((other) => other !== one).map(({ game }) => game.name);
    }
    for (let at = key.lastIndexOf("/"); at > 0; at = key.lastIndexOf("/", at - 1)) {
      for (const outer of byFolder.get(key.slice(0, at)) ?? []) {
        for (const inner of here) {
          of(inner).above.push(outer.game.name);
          of(outer).below.push(inner.game.name);
        }
      }
    }
  }
  return shared;
}

/** The most names in the tooltip of the sign; the others are counted. */
const MOST_NAMES = 5;

/** What the sign says: one line for each kind. */
export function neighboursText({ same, above, below }: FolderNeighbours): string {
  const names = (all: string[]) => {
    const some = all.slice(0, MOST_NAMES).join(", ");
    return all.length > MOST_NAMES ? tr("{0} and {1} more", some, all.length - MOST_NAMES) : some;
  };
  return [
    same.length > 0 && tr("Check this folder: it is also the folder of {0}.", names(same)),
    above.length > 0 && tr("Check this folder: it is inside the folder of {0}.", names(above)),
    below.length > 0 && tr("Check this folder: it also holds the folder of {0}.", names(below)),
  ]
    .filter(Boolean)
    .join("\n");
}

/** Qt's "%v/%m file processed (%p%)". */
export function progressText(done: number, total: number): string {
  const percent = total > 0 ? Math.floor((done * 100) / total) : 0;
  return tr("%v/%m file processed (%p%)").replace("%v", String(done)).replace("%m", String(total)).replace("%p", String(percent));
}

/** The line above the list, all bold as in 3.x (some translations have no <b>). */
function headline(phase: Phase, source: GameSource, launcher: string | null, count: number): string {
  let text: string;
  if (phase === "searching") text = tr("<b>Analysis in progress...</b>");
  else if (phase === "done") text = tr("<b>Analysis complete</b>");
  else if (source.kind === "steam") text = trn("{0} Steam game selected", "<b>{0} Steam games selected</b>", count);
  else if (launcher) text = trn("{0} item", "<b>{0} items</b>", count);
  else text = trn("{0} file detected", "<b>{0} files detected</b>", count);
  return text.replace(/<\/?b>/g, "");
}

function explanation(phase: Phase, source: GameSource): string {
  if (phase === "searching") return tr("Scanning for save paths. Results will appear as they are found.");
  if (phase === "done") return tr("Profiles will be created with the detected save paths. You can still remove any you don't want.");
  return source.kind === "steam"
    ? tr("Click 'Start Analysis' to scan for save paths. You can remove games you don't want before starting.")
    : tr("Click 'Start Analysis' to scan for save paths. You can remove items you don't want before starting.");
}

/** Shortened as in "Confirm Save Path" (setting "Shorten paths"): the service
 *  splits the path, the whole one is in the tooltip. */
function FoundPathText({ found, warning }: { found: FoundPath; warning: string }) {
  const [head, tail] = pathParts(found.rest);
  return (
    <span className="game-row-path" title={found.path}>
      {warning && (
        <span className="game-row-warning" role="img" title={warning} aria-label={warning}>
          <WarningGlyph size={16} />
        </span>
      )}
      {found.prefix && <b className="path-prefix">{found.prefix}</b>}
      <span className="path-head">{head}</span>
      <span className="path-tail">{tail}</span>
    </span>
  );
}

function warningOf(neighbours: FolderNeighbours | undefined): string {
  return neighbours ? neighboursText(neighbours) : "";
}

/** The games with the sign, in the log. */
function logShared(games: ListedGame[], shared: ReadonlyMap<number, FolderNeighbours>) {
  const names = games.filter((game) => shared.has(game.id)).map((game) => game.name);
  if (names.length === 0) return;
  const some = names.slice(0, 20).join(", ") + (names.length > 20 ? `, ... and ${names.length - 20} more` : "");
  logLine("info", `Games whose folder is also (or holds, or is inside) the folder of another one of the list, shown with a sign: ${some}`);
}

/** Memoized: a result draws one row again, not hundreds. */
const Row = memo(function Row({
  game,
  result,
  searching,
  started,
  warning,
  remove,
}: {
  game: ListedGame;
  result: GameAnalyzed | undefined;
  /** This one is being searched now. */
  searching: boolean;
  /** The search started: before it the whole line is for the name. */
  started: boolean;
  /** Other games in the same folder; "" = none. */
  warning: string;
  remove: (id: number) => void;
}) {
  return (
    <div className={`game-row ${started ? "searched" : ""}`} role="listitem">
      <span className="game-row-name" title={game.path}>
        <span className="item-text">{game.name}</span>
        {game.existing && (
          <span className="existing-mark" title={`${game.existing.name}\n${game.existing.path}`}>
            {tr("[EXISTING PROFILE]")}
          </span>
        )}
      </span>
      {result?.found && <FoundPathText found={result.found} warning={warning} />}
      {started && !result?.found && (
        <span className={`game-row-path ${result ? "missing" : "waiting"}`}>
          {result ? tr("(No path found)") : searching ? tr("Analyzing...") : ""}
        </span>
      )}
      <button type="button" className="game-row-bin" title={tr("Remove this profile")} aria-label={tr("Remove this profile")} onClick={() => remove(game.id)}>
        <TrashIcon size={18} />
      </button>
    </div>
  );
});

export function MultiProfilePage({
  service,
  ask,
  source,
  launcher,
  games: first,
  save,
  onSearching,
  onDone,
}: {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  source: GameSource;
  /** The library's launcher; null for files and Steam games. */
  launcher: string | null;
  games: ListedGame[];
  /** Saves the profiles; false = not done, the list stays open. */
  save: (games: GameWithFolder[]) => Promise<boolean>;
  /** The search starts or ends: the bar at the bottom of the window. */
  onSearching: (now: boolean) => void;
  onDone: (saved: boolean) => void;
}) {
  const [games, setGames] = useState(first);
  const [phase, setPhase] = useState<Phase>("ready");
  const [results, setResults] = useState<Results>(new Map());
  /** The games whose search started, in order: a few are searched together. */
  const [begun, setBegun] = useState<readonly number[]>([]);
  const [filter, setFilter] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => list.current?.focus(), []);
  const tellSearching = useRef(onSearching);
  useEffect(() => {
    tellSearching.current = onSearching;
  });
  const isSearching = phase === "searching";
  useEffect(() => {
    if (!isSearching) return;
    const tell = tellSearching.current;
    tell(true);
    return () => tell(false);
  }, [isSearching]);
  // False after the page closes: late answers are ignored.
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
      void service.stopAnalysis().catch(() => undefined);
    };
  }, [service]);

  const remove = useCallback((id: number) => {
    setGames((all) => all.filter((game) => game.id !== id));
    // The button that had the focus is gone.
    list.current?.focus();
  }, []);
  const shown = useMemo(() => {
    const term = (filter ?? "").trim().toLowerCase();
    return term ? games.filter((game) => game.name.toLowerCase().includes(term)) : games;
  }, [games, filter]);
  const processed = games.filter((game) => results.has(game.id)).length;
  const ready = useMemo(() => gamesWithFolder(games, results), [games, results]);
  const shared = useMemo(() => sharedFolders(ready), [ready]);
  const atTheEnd = useRef({ games, shared });
  useEffect(() => {
    atTheEnd.current = { games, shared };
  });
  // Once, when the search ends: not again for each line removed.
  useEffect(() => {
    if (phase === "done") logShared(atTheEnd.current.games, atTheEnd.current.shared);
  }, [phase]);

  const start = async () => {
    setPhase("searching");
    setResults(new Map());
    setBegun([]);
    try {
      await service.analyzeGames(
        source,
        games.map(({ id, name, path, appId }) => ({ id, name, path, appId })),
        (step) => {
          if (!open.current) return;
          if (step.type === "started") setBegun((all) => [...all, step.id]);
          else setResults((all) => new Map(all).set(step.game.id, step.game));
        },
      );
      if (open.current) setPhase("done");
    } catch (error) {
      if (!open.current) return;
      setPhase("ready");
      setResults(new Map());
      await ask({ title: tr("Path Search Error"), text: errorBox(asErrorView(error)), rich: true, icon: "critical" });
    }
  };

  // The games still to search were removed: nothing left to wait for.
  const nothingLeft = phase === "searching" && processed === games.length;
  useEffect(() => {
    if (nothingLeft) void service.stopAnalysis().catch(() => undefined);
  }, [nothingLeft, service]);

  // Not while saving: the profiles are already on their way.
  const cancel = () => {
    if (saving) return;
    if (phase === "searching") logLine("info", "The user stopped the search of the games to add");
    onDone(false);
  };
  const latest = useRef({ cancel, filter });
  useEffect(() => {
    latest.current = { cancel, filter };
  });
  // Esc goes back (first out of the search box), any other character
  // searches; a message box over the page has the keyboard for itself.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (topLayer()) return;
      if (event.key === "Escape") {
        if (latest.current.filter === null) latest.current.cancel();
        else {
          setFilter(null);
          list.current?.focus();
        }
      } else if (typedCharacter(event)) {
        event.preventDefault();
        setFilter((text) => (text ?? "") + event.key);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const add = async () => {
    setSaving(true);
    const saved = await save(ready).finally(() => setSaving(false));
    if (saved) onDone(true);
  };

  // The line names the oldest one still searched, so it does not flicker.
  const inSearch = new Set(begun.filter((id) => !results.has(id)));
  const oldest = begun.find((id) => inSearch.has(id)) ?? begun.at(-1);
  const searchedNow = games.find((game) => game.id === oldest);
  let line = "";
  if (games.length === 0) line = tr("No profiles to analyze.");
  else if (phase === "done") line = tr("Analysis complete.");
  else if (phase === "searching") {
    line = searchedNow ? tr("Analyzing: {0}", searchedNow.name) : tr("Initializing...");
  }

  let main = { text: tr("Start Analysis"), enabled: games.length > 0 };
  if (phase === "searching") main = { text: tr("Analyzing..."), enabled: false };
  else if (phase === "done") {
    const text = ready.length === 1 ? tr("Add {0} profile", 1) : tr("Add {0} profiles", ready.length);
    main = { text, enabled: ready.length > 0 && !saving };
  }

  return (
    <fieldset className="group panel-group games-page">
      <legend>{launcher ? tr("{0} Library", launcher) : tr("Manage Profiles")}</legend>
      <div className="panel-body">
        <div className="games-head">
          <b>{headline(phase, source, launcher, games.length)}</b>
          <span className="games-explanation">{explanation(phase, source)}</span>
        </div>
        {phase !== "ready" && (
          <div
            className="games-progress"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={games.length}
            aria-valuenow={processed}
          >
            <div className="games-progress-fill" style={{ width: `${games.length ? (processed * 100) / games.length : 0}%` }} />
            <div className="games-progress-text">{progressText(processed, games.length)}</div>
          </div>
        )}
        {filter !== null && (
          <input
            className="text-input game-search"
            autoFocus
            value={filter}
            placeholder={tr("Search profiles...")}
            onChange={(event) => setFilter(event.target.value)}
          />
        )}
        <div ref={list} className="games-list" role="list" tabIndex={0}>
          {shown.map((game) => (
            <Row key={game.id} game={game} result={results.get(game.id)} searching={phase === "searching" && inSearch.has(game.id)} started={phase !== "ready"} warning={warningOf(shared.get(game.id))} remove={remove} />
          ))}
        </div>
        <div className="panel-buttons">
          <span className="games-line" role="status">
            {line}
          </span>
          <button
            type="button"
            className="panel-button wide-button save-button"
            data-pad-key="Start"
            data-pad-first
            disabled={!main.enabled}
            onClick={() => void (phase === "done" ? add() : start())}
          >
            {main.text}
          </button>
          <button type="button" className="panel-button" data-pad-key="B" disabled={saving} onClick={cancel}>
            {tr("Cancel")}
          </button>
        </div>
      </div>
    </fieldset>
  );
}
