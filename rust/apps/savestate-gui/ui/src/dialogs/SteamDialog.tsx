// SteamDialog.tsx — "Manage Steam": the installed Steam games (3.x
// dialogs/steam_dialog.py).
//
// The list shows at once. The Steam Cloud status of each game comes later
// from the Steam store, one answer at a time; closing the window stops the
// questions. One game (selected, checked or double-clicked) is configured
// alone; two or more checked games go to the "Manage Profiles" list.
// Here only the choice: ProfileCreationManager does the rest.

import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { SteamAccountView, SteamGameRow } from "../api/types";
import { asErrorView } from "../api/types";
import { errorBox, errorLine } from "../common/errors";
import { tr } from "../common/i18n";
import { Icon } from "../gui_components/svg_icons";
import { Dialog, type MessageOptions } from "./Dialog";

/** The games whose name or AppID holds the text. */
export function findGames(games: SteamGameRow[], text: string): SteamGameRow[] {
  const term = text.trim().toLowerCase();
  return term ? games.filter((game) => game.name.toLowerCase().includes(term) || game.appId.includes(term)) : games;
}

/** What "Configure" works on: the checked games, else the selected one. */
export function gamesToConfigure(games: SteamGameRow[], checked: ReadonlySet<string>, selected: string | null): SteamGameRow[] {
  const picked = games.filter((game) => checked.has(game.appId));
  return picked.length > 0 ? picked : games.filter((game) => game.appId === selected);
}

/** 3.x: "Configure Selected Profile", or how many games are checked. */
export function configureText(checked: number): string {
  if (checked === 0) return tr("Configure Selected Profile");
  return checked === 1 ? tr("Configure Selected (1)") : tr("Configure Selected ({0})", checked);
}

function CloudIcon({ cloud }: { cloud: boolean | null }) {
  const [name, text] =
    cloud === null
      ? (["cloud", tr("Steam Cloud Saves: Unknown")] as const)
      : cloud
        ? (["steamCloudYes", tr("Steam Cloud Saves: Yes")] as const)
        : (["steamCloudNo", tr("Steam Cloud Saves: No")] as const);
  return (
    <span className="steam-cloud" role="img" aria-label={text} title={text}>
      <Icon name={name} size={20} />
    </span>
  );
}

interface RowActions {
  select: (appId: string) => void;
  toggle: (appId: string) => void;
  open: (game: SteamGameRow) => void;
}

/** Memoized: each answer of the store draws one row again, not hundreds. */
const GameRow = memo(function GameRow({
  game,
  checked,
  selected,
  actions,
}: {
  game: SteamGameRow;
  checked: boolean;
  selected: boolean;
  actions: RowActions;
}) {
  return (
    <div
      id={`steam-${game.appId}`}
      role="option"
      aria-selected={selected}
      className={`steam-row ${selected ? "selected" : ""}`}
      onClick={() => actions.select(game.appId)}
      onDoubleClick={() => actions.open(game)}
    >
      <span className="steam-check" onDoubleClick={(event) => event.stopPropagation()}>
        <input type="checkbox" tabIndex={-1} aria-label={game.name} checked={checked} onChange={() => actions.toggle(game.appId)} />
      </span>
      <span className="steam-name" title={game.installDir}>
        <span className="item-text">{game.name}</span>
        {game.existing && (
          <span className="existing-mark" title={`${game.existing.name}\n${game.existing.path}`}>
            {tr("[EXISTING PROFILE]")}
          </span>
        )}
      </span>
      <CloudIcon cloud={game.cloud} />
      <span className="steam-id">{tr("AppID: {0}", game.appId)}</span>
    </div>
  );
});

/** GameDialogs.css `.steam-row`. */
const ROW_HEIGHT = 38;
const MIN_ROWS = 3;

export function SteamDialog({
  service,
  ask,
  onDone,
}: {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** The games to configure, or null when the window is closed. */
  onDone: (games: SteamGameRow[] | null) => void;
}) {
  const [games, setGames] = useState<SteamGameRow[]>([]);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [selected, setSelected] = useState<string | null>(null);
  const [filter, setFilter] = useState<string | null>(null);
  const [status, setStatus] = useState(() => tr("Scanning Steam games..."));
  const [loading, setLoading] = useState(true);
  const list = useRef<HTMLDivElement>(null);
  // Each load has its number: the answers of an older one are ignored.
  const run = useRef(0);

  const load = useCallback(
    async (askAll: boolean) => {
      const mine = ++run.current;
      const old = () => mine !== run.current;
      let found: SteamGameRow[];
      try {
        found = await service.steamGames();
      } catch (error) {
        if (old()) return;
        const problem = asErrorView(error);
        setGames([]);
        setLoading(false);
        setStatus(errorLine(problem));
        await ask({ title: tr("Steam Scan Error"), text: errorBox(problem), rich: true, icon: "warning" });
        return;
      }
      if (old()) return;
      setGames(found);
      setChecked((now) => new Set(found.map((game) => game.appId).filter((id) => now.has(id))));
      setSelected((now) => (found.some((game) => game.appId === now) ? now : null));
      setLoading(false);
      if (found.length === 0) {
        setStatus(tr("No games found."));
        return;
      }
      const ready = askAll
        ? tr("List updated. {0} games found.", found.length)
        : tr("Loaded {0} games. Select a game and click Configure.", found.length);
      setStatus(ready);
      const names = new Map(found.map((game) => [game.appId, game.name]));
      await service
        .steamCloud([...names.keys()], askAll, (step) => {
          if (old()) return;
          if (step.type === "asking") {
            setStatus(tr("Checking Steam Cloud support ({0}/{1}): {2}", step.done + 1, step.total, names.get(step.appId) ?? step.appId));
            return;
          }
          const { appId, cloud } = step.row;
          setGames((now) => now.map((game) => (game.appId === appId && game.cloud !== cloud ? { ...game, cloud } : game)));
        })
        .catch(() => undefined); // The status stays unknown: the list works without it.
      if (!old()) setStatus(ready);
    },
    [service, ask],
  );

  useEffect(() => {
    const timer = setTimeout(() => void load(false));
    return () => {
      clearTimeout(timer);
      run.current += 1;
      void service.stopSteamCloud().catch(() => undefined);
    };
  }, [load, service]);
  useEffect(() => list.current?.focus(), []);
  const refresh = () => {
    setLoading(true);
    setStatus(tr("Scanning Steam games..."));
    void load(true);
  };

  const shown = useMemo(() => findGames(games, filter ?? ""), [games, filter]);
  const picked = gamesToConfigure(games, checked, selected);
  const toggle = useCallback(
    (appId: string) =>
      setChecked((now) => {
        const next = new Set(now);
        if (!next.delete(appId)) next.add(appId);
        return next;
      }),
    [],
  );
  const done = useRef(onDone);
  useEffect(() => {
    done.current = onDone;
  });
  const actions = useMemo<RowActions>(
    () => ({ select: setSelected, toggle, open: (game) => done.current([game]) }),
    [toggle],
  );

  const onKey = (event: React.KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      if (picked.length > 0) onDone(picked);
    } else if (event.key === " " && selected !== null) {
      event.preventDefault();
      toggle(selected);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (shown.length === 0) return;
      const at = shown.findIndex((game) => game.appId === selected);
      const next = at < 0 ? 0 : Math.min(shown.length - 1, Math.max(0, at + (event.key === "ArrowDown" ? 1 : -1)));
      setSelected(shown[next].appId);
      document.getElementById(`steam-${shown[next].appId}`)?.scrollIntoView({ block: "nearest" });
    }
  };

  return (
    <Dialog
      title={tr("Steam Games Management")}
      onClose={() => onDone(null)}
      width={680}
      className="steam-dialog"
      onType={(character) => setFilter((now) => (now ?? "") + character)}
      onEscape={() => {
        if (filter === null) return false;
        setFilter(null);
        list.current?.focus();
        return true;
      }}
    >
      <div className="dialog-label">{tr("Installed Steam Games:")}</div>
      <div className="steam-table">
        <div className="steam-header">
          <span />
          <span>{tr("Game Name")}</span>
          <span className="center" title={tr("Steam Cloud Saves")}>
            {tr("Cloud")}
          </span>
          <span className="center">AppID</span>
        </div>
        <div
          ref={list}
          className="steam-list"
          // As high as all the games: a search does not move the window.
          style={{ height: Math.max(MIN_ROWS, games.length) * ROW_HEIGHT }}
          role="listbox"
          tabIndex={0}
          aria-label={tr("Installed Steam Games:")}
          aria-activedescendant={selected ? `steam-${selected}` : undefined}
          onKeyDown={onKey}
        >
          {shown.map((game) => (
            <GameRow
              key={game.appId}
              game={game}
              checked={checked.has(game.appId)}
              selected={game.appId === selected}
              actions={actions}
            />
          ))}
        </div>
      </div>
      {filter !== null && (
        <input
          className="text-input game-search"
          // Typing on the list opened it: go on typing here.
          autoFocus
          value={filter}
          placeholder={tr("Search...")}
          onChange={(event) => setFilter(event.target.value)}
          onKeyDown={(event) => (event.key === "Enter" || event.key.startsWith("Arrow")) && onKey(event)}
        />
      )}
      <div className="steam-status" role="status" title={status}>
        {status}
      </div>
      <div className="dialog-buttons">
        <button type="button" className="save-button" disabled={picked.length === 0} onClick={() => onDone(picked)}>
          {configureText(checked.size)}
        </button>
        <button type="button" disabled={loading} onClick={refresh}>
          {tr("Refresh Games List")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Close")}
        </button>
      </div>
    </Dialog>
  );
}

/** "Mario (Recent) [21/12/2026 18:30]", as 3.x wrote it. */
export function accountText(account: SteamAccountView): string {
  let text = account.name;
  if (account.recent) text += ` ${tr("(Recent)")}`;
  if (account.lastUsed) {
    const date = new Date(account.lastUsed * 1000);
    const two = (value: number) => String(value).padStart(2, "0");
    text += ` [${two(date.getDate())}/${two(date.getMonth() + 1)}/${date.getFullYear()} ${two(date.getHours())}:${two(date.getMinutes())}]`;
  }
  return text;
}

/** "Select Steam Profile": several accounts used Steam on this computer. */
export function SteamAccountDialog({
  accounts,
  games,
  onDone,
}: {
  accounts: SteamAccountView[];
  /** How many games are being configured. */
  games: number;
  onDone: (account: string | null) => void;
}) {
  const [account, setAccount] = useState(() => (accounts.find((one) => one.recent) ?? accounts[0]).id);
  const combo = useRef<HTMLSelectElement>(null);
  useEffect(() => combo.current?.focus(), []);
  return (
    <Dialog title={tr("Select Steam Profile")} onClose={() => onDone(null)} minWidth={440} className="combo-dialog">
      <div className="dialog-label pre">
        {games > 1
          ? tr("You are configuring {0} games.\nMultiple Steam profiles found.\nSelect the Steam account to use for ALL games:", games)
          : tr("Multiple Steam profiles found.\nSelect the correct one (usually the most recent):")}
      </div>
      <select
        ref={combo}
        className="combo"
        value={account}
        onChange={(event) => setAccount(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          event.preventDefault();
          onDone(account);
        }}
      >
        {accounts.map((one) => (
          <option key={one.id} value={one.id}>
            {accountText(one)}
          </option>
        ))}
      </select>
      <div className="dialog-buttons">
        <button type="button" className="save-button" onClick={() => onDone(account)}>
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
