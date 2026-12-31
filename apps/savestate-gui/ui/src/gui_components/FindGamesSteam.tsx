// FindGamesSteam.tsx — what the category of Steam has more than the others:
// the Steam Cloud status of each game and the Steam account (3.x
// dialogs/steam_dialog.py).
//
// The Steam store is asked only while the category is open, one game at a
// time; the answers are kept by the service.

import { useEffect, useState } from "react";
import type { Service } from "../api/service";
import type { FoundGameView, FoundPath, SteamAccountView } from "../api/types";
import { tr } from "../common/i18n";
import { Icon } from "./svg_icons";

/** Steam Cloud: yes, no, or not known (yet). */
export function SteamCloud({ cloud }: { cloud: boolean | null }) {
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

/** What the store said since the category was opened, by AppID. */
export function useSteamCloud(service: Service, open: boolean, games: FoundGameView[]): ReadonlyMap<string, boolean | null> {
  const [clouds, setClouds] = useState<ReadonlyMap<string, boolean | null>>(new Map());
  // One text: the games change at each result of the search, their numbers do not.
  const appIds = games.flatMap(({ appId }) => (appId ? [appId] : [])).join(" ");
  useEffect(() => {
    if (!open || !appIds) return;
    let current = true;
    service
      .steamCloud(appIds.split(" "), false, (step) => {
        if (current && step.type === "answered") setClouds((now) => new Map(now).set(step.row.appId, step.row.cloud));
      })
      .catch(() => undefined); // The status stays unknown: the list works without it.
    return () => {
      current = false;
      void service.stopSteamCloud().catch(() => undefined);
    };
  }, [service, open, appIds]);
  return clouds;
}

/** The Steam accounts of this computer; the most recent is the chosen one. */
export function useSteamAccounts(service: Service, open: boolean) {
  const [accounts, setAccounts] = useState<SteamAccountView[]>([]);
  const [picked, setAccount] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    let current = true;
    service
      .steamAccounts()
      .then((all) => (current ? setAccounts(all) : undefined))
      .catch(() => undefined); // The search uses the most recent one.
    return () => {
      current = false;
    };
  }, [service, open]);
  const account = picked ?? (accounts.find(({ recent }) => recent) ?? accounts[0])?.id ?? null;
  return { accounts, account, setAccount };
}

/** A folder of one Steam account: `userdata\<number>`. */
function isOfAccount(path: string): boolean {
  return /[\\/]userdata[\\/]\d+([\\/]|$)/i.test(path);
}

/** Without the folder that belongs to the account of before. */
export function withoutAccountSaves<Game extends FoundGameView>(game: Game): Game {
  return game.found && isOfAccount(game.found.path) ? { ...game, found: null } : game;
}

/** Another account changes only the folders of the accounts: the one of the
 *  list of save folders is better than the one the search guesses. */
export function changesFolder(game: FoundGameView, found: FoundPath | null): boolean {
  return !game.found || (found !== null && isOfAccount(found.path));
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

/** Shown only when several accounts used Steam on this computer. */
export function SteamAccounts({
  accounts,
  chosen,
  disabled,
  choose,
}: {
  accounts: SteamAccountView[];
  chosen: string | null;
  disabled: boolean;
  choose: (id: string) => void;
}) {
  return (
    <select
      className="combo find-account"
      title={tr("Steam account whose saves are searched")}
      aria-label={tr("Steam account whose saves are searched")}
      value={chosen ?? ""}
      disabled={disabled}
      onChange={(event) => choose(event.target.value)}
    >
      {accounts.map((one) => (
        <option key={one.id} value={one.id}>
          {accountText(one)}
        </option>
      ))}
    </select>
  );
}
