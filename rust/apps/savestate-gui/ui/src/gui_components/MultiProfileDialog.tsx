// MultiProfileDialog.tsx — "Manage Profiles": several games at once (3.x
// gui_components/multi_profile_dialog.py). One list for files dropped
// together, a launcher's library and the games checked in the Steam window.
//
// Three phases: the list (remove what is not wanted), the search (results
// come one by one, Cancel stops it and creates nothing), the result ("Add
// N profiles", only the games with a folder). Scores are shown only in the
// 3.x developer mode, which 4.0 does not have yet.

import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { ExistingProfile, GameAnalyzed, GameSource } from "../api/types";
import { asErrorView } from "../api/types";
import { tr, trn } from "../common/i18n";
import { Dialog, type MessageOptions } from "../dialogs/Dialog";
import { TrashIcon } from "./svg_icons";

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

/** Qt's "%v/%m file processed (%p%)". */
export function progressText(done: number, total: number): string {
  const percent = total > 0 ? Math.floor((done * 100) / total) : 0;
  return tr("%v/%m file processed (%p%)").replace("%v", String(done)).replace("%m", String(total)).replace("%p", String(percent));
}

/** The line above the list. The 3.x texts are all bold: here only their number is. */
function headline(phase: Phase, source: GameSource, launcher: string | null, count: number): string {
  let text: string;
  if (phase === "searching") return tr("<b>Analysis in progress...</b>").replace(/<\/?b>/g, "");
  if (phase === "done") return tr("<b>Analysis complete</b>").replace(/<\/?b>/g, "");
  if (source.kind === "steam") text = trn("{0} Steam game selected", "<b>{0} Steam games selected</b>", count);
  else if (launcher) text = trn("{0} item", "<b>{0} items</b>", count);
  else text = trn("{0} file detected", "<b>{0} files detected</b>", count);
  return text.replace(/<\/?b>/g, "").replace(String(count), `<b>${count}</b>`);
}

function explanation(phase: Phase, source: GameSource): string {
  if (phase === "searching") return tr("Scanning for save paths. Results will appear as they are found.");
  if (phase === "done") return tr("Profiles will be created with the detected save paths. You can still remove any you don't want.");
  return source.kind === "steam"
    ? tr("Click 'Start Analysis' to scan for save paths. You can remove games you don't want before starting.")
    : tr("Click 'Start Analysis' to scan for save paths. You can remove items you don't want before starting.");
}

/** Memoized: a result draws one card again, not hundreds. */
const Card = memo(function Card({
  game,
  result,
  searching,
  remove,
}: {
  game: ListedGame;
  result: GameAnalyzed | undefined;
  /** This one is being searched now. */
  searching: boolean;
  remove: (id: number) => void;
}) {
  return (
    <div className="game-card" role="listitem">
      <div className="game-card-text">
        <div className="game-card-name" title={game.path}>
          <span className="item-text">{game.name}</span>
          {game.existing && (
            <span className="existing-mark" title={`${game.existing.name}\n${game.existing.path}`}>
              {tr("[EXISTING PROFILE]")}
            </span>
          )}
        </div>
        {result?.found && (
          <div className="game-card-path" title={result.found.path}>
            {result.found.path}
          </div>
        )}
        {result && !result.found && <div className="game-card-path missing">{tr("(No path found)")}</div>}
        {!result && searching && <div className="game-card-path waiting">{tr("Analyzing...")}</div>}
      </div>
      <button type="button" className="game-card-bin" title={tr("Remove this profile")} aria-label={tr("Remove this profile")} onClick={() => remove(game.id)}>
        <TrashIcon size={22} />
      </button>
    </div>
  );
});

export function MultiProfileDialog({
  service,
  ask,
  source,
  launcher,
  games: first,
  save,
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
  onDone: (saved: boolean) => void;
}) {
  const [games, setGames] = useState(first);
  const [phase, setPhase] = useState<Phase>("ready");
  const [results, setResults] = useState<Results>(new Map());
  const [now, setNow] = useState<number | null>(null);
  const [filter, setFilter] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => list.current?.focus(), []);
  // False after the window closes: late answers are ignored.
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

  const start = async () => {
    setPhase("searching");
    setResults(new Map());
    try {
      await service.analyzeGames(
        source,
        games.map(({ id, name, path, appId }) => ({ id, name, path, appId })),
        (step) => {
          if (!open.current) return;
          if (step.type === "started") setNow(step.id);
          else setResults((all) => new Map(all).set(step.game.id, step.game));
        },
      );
      if (open.current) setPhase("done");
    } catch (error) {
      if (!open.current) return;
      setPhase("ready");
      setResults(new Map());
      await ask({ title: tr("Path Search Error"), text: asErrorView(error).message, icon: "critical" });
    }
  };

  // The games still to search were removed: nothing left to wait for.
  const nothingLeft = phase === "searching" && processed === games.length;
  useEffect(() => {
    if (nothingLeft) void service.stopAnalysis().catch(() => undefined);
  }, [nothingLeft, service]);

  // Not while saving: the profiles are already on their way.
  const cancel = () => {
    if (!saving) onDone(false);
  };
  const add = async () => {
    setSaving(true);
    const saved = await save(ready).finally(() => setSaving(false));
    if (saved) onDone(true);
  };

  const searchedNow = games.find((game) => game.id === now);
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
    <Dialog
      title={launcher ? tr("{0} Library", launcher) : tr("Manage Profiles")}
      onClose={cancel}
      width={680}
      height={720}
      className="games-dialog"
      onType={(character) => setFilter((text) => (text ?? "") + character)}
      onEscape={() => {
        if (filter === null) return false;
        setFilter(null);
        list.current?.focus();
        return true;
      }}
    >
      {/* Our own translations, with <b>; the only value is a number. */}
      <div className="games-headline" dangerouslySetInnerHTML={{ __html: headline(phase, source, launcher, games.length) }} />
      <div className="games-explanation">{explanation(phase, source)}</div>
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
      {line && (
        <div className="games-line" role="status">
          {line}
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
          <Card key={game.id} game={game} result={results.get(game.id)} searching={phase === "searching" && game.id === now} remove={remove} />
        ))}
      </div>
      <div className="dialog-buttons">
        <button
          type="button"
          className="save-button"
          data-pad-key="Start"
          data-pad-first
          disabled={!main.enabled}
          onClick={() => void (phase === "done" ? add() : start())}
        >
          {main.text}
        </button>
        <button type="button" disabled={saving} onClick={cancel}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
