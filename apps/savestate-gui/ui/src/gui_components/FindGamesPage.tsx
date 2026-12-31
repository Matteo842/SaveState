// FindGamesPage.tsx — "Find Games" (new in 4.1, issue 71): the games of this
// computer that have no profile yet, with one category for each launcher and
// one for the games that no launcher has, found by the saves they left. A
// page in place of the Home, as "Manage Profiles".
//
// It works by itself from the moment it opens: the save folders the list
// knows are there at once, the others are searched. No game starts with the
// tick: nothing becomes a profile without the user's choice and
// "Add N profiles", which counts the ticks of all the categories.
//
// The category of Steam also does what the window "Manage Steam" did
// (FindGamesSteam.tsx): it has the games with a profile too.

import { memo, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { AnalysisStep, ExistingProfile, FoundGamesView, FoundGameView, GameAnalyzed, GameSource } from "../api/types";
import { asErrorView } from "../api/types";
import { errorBox } from "../common/errors";
import { folderKey } from "../common/format";
import { tr } from "../common/i18n";
import { logLine } from "../common/log";
import { topLayer } from "../controller/layers";
import { type MessageOptions, typedCharacter } from "../dialogs/Dialog";
import { changesFolder, SteamAccounts, SteamCloud, useSteamAccounts, useSteamCloud, withoutAccountSaves } from "./FindGamesSteam";
import { FoundPathText, type GameWithFolder, neighboursText, progressText, sharedFolders } from "./MultiProfileDialog";

/** One game of the page. */
export interface FoundRow extends FoundGameView {
  /** Its number in the page, for the search. */
  id: number;
  /** null: found by its saves. */
  launcher: string | null;
  executable: string | null;
  ticked: boolean;
}

/** The games of one launcher, by its name; null: found by their saves. */
type Category = "all" | { launcher: string | null };
const STEAM = "Steam";

/** The launchers whose games were named by hand. */
const NAMED_BY_HAND = new Set(["Playnite", "Heroic"]);

export function rowsOf(view: FoundGamesView): FoundRow[] {
  return view.groups
    .flatMap(({ launcher, games }) => games.map((game) => ({ ...game, launcher, executable: null, ticked: false })))
    .map((game, id) => ({ id, ...game }));
}

/** The same folder, or one inside the other. */
function sameSaves(a: string, b: string): boolean {
  const [x, y] = [folderKey(a), folderKey(b)];
  return x === y || x.startsWith(`${y}/`) || y.startsWith(`${x}/`);
}

/**
 * The rows after the search of one game. A game whose folder has a profile
 * already goes away (Steam shows it with its profile); one that turns out to
 * be a game found by its saves takes its place, and its name when somebody
 * wrote it by hand.
 */
export function withResult(rows: FoundRow[], result: GameAnalyzed): FoundRow[] {
  const { found, executable, existing } = result;
  if (existing) {
    return rows.flatMap((row) => {
      if (row.id !== result.id) return [row];
      return row.launcher === STEAM ? [{ ...row, existing, ticked: false }] : [];
    });
  }
  if (!found) return rows;
  const twin = rows.find((row) => row.launcher === null && row.found && sameSaves(row.found.path, found.path));
  return rows
    .filter((row) => row !== twin)
    .map((row) => {
      if (row.id !== result.id) return row;
      const name = twin && NAMED_BY_HAND.has(row.launcher ?? "") ? twin.name : row.name;
      return { ...row, name, found, executable, ticked: row.ticked || Boolean(twin?.ticked) };
    });
}

/** A game that can become a profile. */
const isReady = ({ found, existing }: FoundRow) => found !== null && existing === null;

/** The games of a category that match the search, by name. */
export function rowsShown(rows: FoundRow[], category: Category, text: string): FoundRow[] {
  const term = text.trim().toLowerCase();
  return rows
    .filter((row) => (category === "all" ? row.existing === null : row.launcher === category.launcher))
    .filter(({ name, appId }) => !term || name.toLowerCase().includes(term) || Boolean(appId?.includes(term)))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** What "Select all games" ticks: of the games with one folder, only the first. */
export function oneForEachFolder(rows: FoundRow[]): FoundRow[] {
  const folders = new Set<string>();
  return rows.filter((row) => {
    if (!isReady(row) || !row.found) return false;
    const folder = folderKey(row.found.path);
    return !folders.has(folder) && Boolean(folders.add(folder));
  });
}

function asReady(rows: FoundRow[]): GameWithFolder[] {
  return rows.flatMap(({ id, name, installDir, appId, found, executable }) =>
    found ? [{ game: { id, name, path: installDir ?? found.path, appId, existing: null }, folder: found.path, executable, installDir }] : [],
  );
}

/** Where the saves are, or why there is no tick. */
function RowFolder({ row, searching, warning, configure }: { row: FoundRow; searching: boolean; warning: string; configure: (() => void) | null }) {
  if (row.found && !row.existing) return <FoundPathText found={row.found} warning={warning} />;
  if (searching && !row.existing) return <span className="game-row-path waiting">{tr("Analyzing...")}</span>;
  const text = row.existing ? tr("Already has a profile") : tr("(No path found)");
  const kind = row.existing ? "waiting" : "missing";
  if (!configure) return <span className={`game-row-path ${kind}`}>{text}</span>;
  const current = row.existing ? `${row.existing.name}\n${row.existing.path}\n\n` : "";
  return (
    <span className={`game-row-path ${kind}`}>
      <button type="button" className="find-choose" title={current + tr("Click to choose its save folder")} onClick={configure}>
        {text}
      </button>
    </span>
  );
}

const Row = memo(function Row({
  row,
  searching,
  warning,
  cloud,
  toggle,
  configure,
}: {
  row: FoundRow;
  /** Its saves are still being searched. */
  searching: boolean;
  /** Other ticked games in the same folder; "" = none. */
  warning: string;
  /** Steam Cloud, in the category of Steam; undefined in the others. */
  cloud: boolean | null | undefined;
  toggle: (id: number, on: boolean) => void;
  /** Its folder by hand; null = not now. */
  configure: ((row: FoundRow) => void) | null;
}) {
  const place = [row.installDir, row.appId && tr("AppID: {0}", row.appId)].filter(Boolean).join("\n");
  return (
    <label className={`game-row find-row ${cloud === undefined ? "" : "with-cloud"} ${isReady(row) ? "" : "no-folder"}`} role="listitem">
      <input type="checkbox" checked={row.ticked} disabled={!isReady(row)} onChange={(event) => toggle(row.id, event.target.checked)} />
      <span className="game-row-name" title={place || undefined}>
        <span className="item-text">{row.name}</span>
      </span>
      <RowFolder row={row} searching={searching} warning={warning} configure={configure && row.appId ? () => configure(row) : null} />
      {cloud !== undefined && <SteamCloud cloud={cloud} />}
    </label>
  );
});

/** The first line of a category: a tick for all its games, then `children`. */
function AllGames({ rows, tick, children }: { rows: FoundRow[]; tick: (rows: FoundRow[], on: boolean) => void; children: ReactNode }) {
  const some = oneForEachFolder(rows);
  const all = some.length > 0 && some.every(({ ticked }) => ticked);
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (box.current) box.current.indeterminate = !all && rows.some(({ ticked }) => ticked);
  });
  return (
    <div className="find-all">
      <label>
        <input ref={box} type="checkbox" checked={all} disabled={some.length === 0} onChange={() => tick(all ? rows : some, !all)} />
        <span>{tr("Select all games")}</span>
      </label>
      {children}
      <span className="find-count">{rows.length === 1 ? tr("1 game") : tr("{0} games", rows.length)}</span>
    </div>
  );
}

/** The categories, with how many games are ticked in each one. */
function Categories({ rows, open, choose }: { rows: FoundRow[]; open: Category; choose: (category: Category) => void }) {
  const launchers = [...new Set(rows.map(({ launcher }) => launcher))];
  const all: { category: Category; name: string }[] = [
    { category: "all", name: tr("All") },
    ...launchers.map((launcher) => ({ category: { launcher }, name: launcher ?? tr("From saves") })),
  ];
  const at = Math.max(0, all.findIndex(({ category }) => isSame(category, open)));
  return (
    <div className="find-tabs" role="tablist">
      {all.map(({ category, name }, index) => {
        const ticked = rows.filter((row) => row.ticked && (category === "all" || row.launcher === category.launcher)).length;
        return (
          <button
            key={index === 0 ? "" : name}
            type="button"
            role="tab"
            aria-selected={index === at}
            className="find-tab"
            title={category !== "all" && category.launcher === null ? tr("Found by their saves") : undefined}
            // The controller goes from category to category from anywhere.
            data-pad-key={index === at - 1 ? "LB" : index === at + 1 ? "RB" : undefined}
            onClick={() => choose(category)}
          >
            {name}
            {ticked > 0 && <span className="find-ticked">({ticked})</span>}
          </button>
        );
      })}
    </div>
  );
}

function isSame(a: Category, b: Category): boolean {
  return a === "all" || b === "all" ? a === b : a.launcher === b.launcher;
}

function headline(view: FoundGamesView | null, count: number): string {
  if (!view) return tr("Looking for games...");
  if (count === 0) return tr("No new games found");
  return count === 1 ? tr("1 new game on this PC") : tr("{0} new games on this PC", count);
}

export function FindGamesPage({
  service,
  ask,
  save,
  configure,
  onSearching,
  onDone,
}: {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** Saves the profiles; false = not done, the page stays open. */
  save: (games: GameWithFolder[]) => Promise<boolean>;
  /** The folder of one Steam game, chosen by the user; null = nothing done. */
  configure: (game: FoundGameView, account: string | null) => Promise<ExistingProfile | null>;
  /** The bar at the bottom of the window. */
  onSearching: (now: boolean) => void;
  onDone: (added: boolean) => void;
}) {
  const [view, setView] = useState<FoundGamesView | null>(null);
  const [rows, setRows] = useState<FoundRow[]>([]);
  /** The games whose saves must be searched, and the ones done. */
  const [wanted, setWanted] = useState<ReadonlySet<number>>(new Set());
  const [done, setDone] = useState<ReadonlySet<number>>(new Set());
  const [searching, setSearching] = useState(true);
  const [chosen, setChosen] = useState<Category>("all");
  const [text, setText] = useState("");
  /** Profiles are being saved, or a game is being configured. */
  const [saving, setSaving] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const open = useRef(true);
  /** One more: search again. */
  const [attempt, setAttempt] = useState(0);

  const tellSearching = useRef(onSearching);
  useEffect(() => {
    tellSearching.current = onSearching;
  });
  const works = searching || downloading;
  useEffect(() => {
    if (!works) return;
    const tell = tellSearching.current;
    tell(true);
    return () => tell(false);
  }, [works]);

  const problem = useCallback(
    (error: unknown) => ask({ title: tr("Find Games"), text: errorBox(asErrorView(error)), rich: true, icon: "critical" }),
    [ask],
  );

  /** The saves of some games; `isOpen` false: nobody waits for the answers. */
  const searchSaves = useCallback(
    async (source: GameSource, games: FoundRow[], isOpen: () => boolean) => {
      setWanted(new Set(games.map(({ id }) => id)));
      setDone(new Set());
      if (games.length === 0) return;
      const onStep = (step: AnalysisStep) => {
        if (!isOpen() || step.type !== "finished") return;
        const { game } = step;
        setRows((now) => {
          const row = now.find(({ id }) => id === game.id);
          return source.kind === "steam" && row && !changesFolder(row, game.found) ? now : withResult(now, game);
        });
        setDone((now) => new Set(now).add(game.id));
      };
      await service.analyzeGames(
        source,
        games.map(({ id, name, installDir, appId }) => ({ id, name, path: installDir ?? "", appId })),
        onStep,
      );
    },
    [service],
  );

  // Each search starts from a page without games.
  useEffect(() => {
    let current = true;
    if (attempt > 0) logLine("info", "Find Games searches again");
    const search = async () => {
      const next = await service.findGames();
      if (!current) return;
      const all = rowsOf(next);
      setView(next);
      setRows(all);
      await searchSaves(
        { kind: "installed" },
        all.filter(({ found, existing }) => !found && !existing),
        () => current,
      );
    };
    search()
      .catch((error) => (current ? problem(error) : null))
      .finally(() => {
        if (current) setSearching(false);
      });
    return () => {
      current = false;
      void service.stopAnalysis().catch(() => undefined);
    };
  }, [service, problem, searchSaves, attempt]);
  useEffect(() => {
    open.current = true;
    list.current?.focus();
    return () => {
      open.current = false;
    };
  }, []);

  const lookAgain = () => {
    setSearching(true);
    setView(null);
    setRows([]);
    setWanted(new Set());
    setDone(new Set());
    setAttempt((now) => now + 1);
  };
  const download = async () => {
    setDownloading(true);
    try {
      await service.updateSaveList();
    } catch (error) {
      if (open.current) await problem(error);
      return;
    } finally {
      setDownloading(false);
    }
    if (open.current) lookAgain();
  };

  // A category whose last game went away has no page.
  const category = chosen !== "all" && rows.some(({ launcher }) => launcher === chosen.launcher) ? chosen : "all";
  const isSteam = category !== "all" && category.launcher === STEAM;
  const cloud = useSteamCloud(service, isSteam, rows);
  const { accounts, account, setAccount } = useSteamAccounts(service, isSteam);
  const shown = useMemo(() => rowsShown(rows, category, text), [rows, category, text]);
  const picked = useMemo(() => asReady(rows.filter((row) => row.ticked && isReady(row))), [rows]);
  const shared = useMemo(() => sharedFolders(picked), [picked]);
  const toggle = useCallback((id: number, on: boolean) => setRows((now) => now.map((row) => (row.id === id ? { ...row, ticked: on } : row))), []);
  const tick = (some: FoundRow[], on: boolean) => {
    const ids = new Set(some.map(({ id }) => id));
    setRows((now) => now.map((row) => (ids.has(row.id) ? { ...row, ticked: on } : row)));
  };
  const chooseCategory = (next: Category) => {
    setChosen(next);
    // Each category starts from its top.
    list.current?.scrollTo?.({ top: 0 });
  };

  /** The saves of another Steam account. */
  const searchAccount = async (id: string) => {
    logLine("info", "Find Games: the saves of another Steam account");
    setAccount(id);
    const fresh = rows.map((row) => (row.launcher === STEAM ? withoutAccountSaves(row) : row));
    setRows(fresh);
    setSearching(true);
    try {
      const games = fresh.filter(({ launcher, existing }) => launcher === STEAM && !existing);
      await searchSaves({ kind: "steam", account: id }, games, () => open.current);
    } catch (error) {
      if (open.current) await problem(error);
    } finally {
      setSearching(false);
    }
  };
  const configureOne = async (row: FoundRow) => {
    setSaving(true);
    const existing = await configure(row, account).finally(() => setSaving(false));
    if (existing) setRows((now) => now.map((one) => (one.id === row.id ? { ...one, existing, ticked: false } : one)));
  };
  const latestConfigure = useRef(configureOne);
  useEffect(() => {
    latestConfigure.current = configureOne;
  });
  const configureRow = useCallback((row: FoundRow) => void latestConfigure.current(row), []);

  // Not while saving: the profiles are already on their way.
  const leave = () => {
    if (saving) return;
    if (searching) logLine("info", "The user left Find Games before the end of the search");
    onDone(false);
  };
  const latest = useRef({ leave, text });
  useEffect(() => {
    latest.current = { leave, text };
  });
  // The keys of "Manage Profiles": Esc goes back, a character searches.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (topLayer()) return;
      if (event.key === "Escape") {
        if (latest.current.text === "") latest.current.leave();
        else {
          setText("");
          list.current?.focus();
        }
      } else if (typedCharacter(event) && event.key !== " ") {
        event.preventDefault();
        setText((now) => now + event.key);
        field.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const add = async () => {
    setSaving(true);
    const saved = await save(picked).finally(() => setSaving(false));
    if (saved) onDone(true);
  };

  const newGames = rows.filter(({ existing }) => existing === null).length;
  return (
    <fieldset className="group panel-group games-page find-page">
      <legend>{tr("Find Games")}</legend>
      <div className="panel-body">
        <div className="games-head find-head">
          <b>{headline(view, newGames)}</b>
          <input
            ref={field}
            className="text-input find-search"
            value={text}
            placeholder={tr("Search...")}
            aria-label={tr("Search...")}
            onChange={(event) => setText(event.target.value)}
          />
        </div>
        {view && !view.list && (
          <div className="find-notice">
            <span>{tr("Some games are not in any launcher: SaveState can recognize them by their saves, with a list to download once (about 3 MB).")}</span>
            <button type="button" className="panel-button" disabled={downloading || saving} onClick={() => void download()}>
              {downloading ? tr("Downloading...") : tr("Download the list")}
            </button>
          </div>
        )}
        {view?.playniteLocked && (
          <div className="find-notice">
            <span>{tr("Playnite is open, so its games are missing. Close it, then search again.")}</span>
            <button type="button" className="panel-button" disabled={works || saving} onClick={lookAgain}>
              {tr("Search again")}
            </button>
          </div>
        )}
        {searching && wanted.size > 0 && (
          <div className="games-progress" role="progressbar" aria-valuemin={0} aria-valuemax={wanted.size} aria-valuenow={done.size}>
            <div className="games-progress-fill" style={{ width: `${(done.size * 100) / wanted.size}%` }} />
            <div className="games-progress-text">{progressText(done.size, wanted.size)}</div>
          </div>
        )}
        {rows.length > 0 && (
          <Categories rows={rows} open={category} choose={chooseCategory} />
        )}
        <div ref={list} className="games-list find-list" role="list" tabIndex={0}>
          {rows.length > 0 && (
            <AllGames rows={shown} tick={tick}>
              {isSteam && accounts.length > 1 && (
                <SteamAccounts accounts={accounts} chosen={account} disabled={works || saving} choose={(id) => void searchAccount(id)} />
              )}
            </AllGames>
          )}
          {rows.length > 0 && shown.length === 0 && <div className="list-empty">{tr("No games found.")}</div>}
          {shown.map((row) => {
            const neighbours = shared.get(row.id);
            return (
              <Row
                key={row.id}
                row={row}
                searching={searching && wanted.has(row.id) && !done.has(row.id)}
                warning={neighbours ? neighboursText(neighbours) : ""}
                cloud={isSteam ? (cloud.get(row.appId ?? "") ?? row.cloud) : undefined}
                toggle={toggle}
                configure={isSteam && !works && !saving ? configureRow : null}
              />
            );
          })}
        </div>
        <div className="panel-buttons">
          <span className="games-line" />
          <button
            type="button"
            className="panel-button wide-button save-button"
            data-pad-key="Start"
            disabled={picked.length === 0 || works || saving}
            onClick={() => void add()}
          >
            {picked.length === 1 ? tr("Add {0} profile", 1) : tr("Add {0} profiles", picked.length)}
          </button>
          <button type="button" className="panel-button" data-pad-key="B" disabled={saving} onClick={leave}>
            {tr("Cancel")}
          </button>
        </div>
      </div>
    </fieldset>
  );
}
