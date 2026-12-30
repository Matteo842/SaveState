// cloudTable.ts — the rows of "Available Backups" (3.x cloud_panel.py
// `_repopulate_table`): the backup folders of this computer and those in
// the cloud, side by side. Pure functions, tested in cloudTable.test.ts.

import type { CloudDifference, CloudFolderRow, CloudLocalView } from "../api/types";

/**
 * What a row says in words. The numbers come from the engine, with the rules
 * of the sync; "same" only when the engine says so.
 */
export type RowState =
  /** Downloaded, but no profile on this computer can use it yet. */
  | "setup"
  /** RomM: no game takes its backups yet. */
  | "unlinked"
  /** Both ways: this computer and another one made backups. */
  | "exchange"
  /** "Upload" would send something. */
  | "upload"
  /** The cloud has something newer. */
  | "download"
  /** Something is only here, and "Upload" would not send it. */
  | "partial"
  /** Up to date. */
  | "same"
  /** Backups on both sides; whether they are the same is not known. */
  | "both"
  | "cloud"
  | "local"
  /** Not connected: what is in the cloud is not known. */
  | "offline"
  /** A folder without backups, on either side. */
  | "empty";

export interface CloudRow {
  /** Unique: the folder, or the id of the group. */
  key: string;
  /** The profile name, or the folder when no profile has it. */
  name: string;
  isGroup: boolean;
  favorite: boolean;
  /** A profile (or a group) has it. */
  known: boolean;
  /** The folders a transfer of this row moves: one, or those of the members. */
  folders: string[];
  localFiles: number;
  cloudFiles: number;
  hasLocal: boolean;
  hasCloud: boolean;
  /** Downloaded, but no profile on this computer can use it yet. */
  needsSetup: boolean;
  /** RomM: whether a game takes its backups; null with the other services. */
  linked: boolean | null;
  /** false: a cloud folder with a name this system cannot use. */
  usable: boolean;
  state: RowState;
  /** null = not compared. Of a group: the sum of its members. */
  difference: CloudDifference | null;
}

export interface RowOptions {
  /** Also the empty folders that no profile has. */
  showAll: boolean;
  needsSetup?: ReadonlySet<string>;
  /** RomM: the folders with a game; null with the other services. */
  linked?: ReadonlySet<string> | null;
}

export type SortColumn = "state" | "profile" | "local" | "cloud";

export interface SortOrder {
  column: SortColumn;
  ascending: boolean;
}

function stateOf(here: number, there: number, connected: boolean, found: CloudDifference | null, upToDate: boolean): RowState {
  if (here + there === 0) return "empty";
  if (!connected) return "offline";
  if (here === 0) return "cloud";
  if (there === 0) return "local";
  if (!found) return "both";
  if (found.toUpload > 0) return found.toDownload > 0 ? "exchange" : "upload";
  if (found.toDownload > 0) return "download";
  if (found.noRoom + found.held > 0) return "partial";
  return upToDate ? "same" : "both";
}

function sumOf(all: CloudDifference[]): CloudDifference | null {
  if (all.length === 0) return null;
  const sum = (key: keyof CloudDifference) => all.reduce((total, one) => total + one[key], 0);
  return {
    toUpload: sum("toUpload"),
    toDownload: sum("toDownload"),
    different: sum("different"),
    noRoom: sum("noRoom"),
    held: sum("held"),
    leftOut: sum("leftOut"),
    olderInCloud: sum("olderInCloud"),
    unsure: sum("unsure"),
  };
}

/** `remote` null = not connected: only this computer is known. */
export function cloudRows(local: CloudLocalView, remote: CloudFolderRow[] | null, options: RowOptions): CloudRow[] {
  const here = new Map(local.folders.map((row) => [row.folder, row]));
  const there = new Map((remote ?? []).map((row) => [row.name, row]));
  const owners = new Map(
    local.profiles.filter((profile) => !profile.isGroup).flatMap((profile) => profile.folders.map((folder) => [folder, profile])),
  );
  const compared = new Map((remote && local.compared ? local.compared : []).map((row) => [row.folder, row]));
  const rows: CloudRow[] = [];
  for (const folder of new Set([...here.keys(), ...there.keys()])) {
    const mine = here.get(folder);
    const cloud = there.get(folder);
    const owner = owners.get(folder);
    const localFiles = mine?.backups ?? 0;
    // Empty folders of deleted profiles only with "Show empty folders".
    if (!options.showAll && !owner && !cloud && localFiles === 0) continue;
    const needsSetup = localFiles > 0 && Boolean(mine?.needsSetup || options.needsSetup?.has(folder));
    const cloudFiles = cloud?.backups ?? 0;
    const difference = compared.get(folder) ?? null;
    // An empty folder without a profile has nothing to send.
    const linked = options.linked && (owner || localFiles > 0) ? options.linked.has(folder) : null;
    let state = stateOf(localFiles, cloudFiles, remote !== null, difference, difference?.upToDate ?? false);
    if (needsSetup) state = "setup";
    else if (linked === false) state = "unlinked";
    rows.push({
      key: folder,
      name: owner?.name ?? folder,
      isGroup: false,
      favorite: owner?.favorite ?? false,
      known: Boolean(owner),
      folders: [folder],
      localFiles,
      cloudFiles,
      // An empty folder left on this computer is not a backup: what is in
      // the cloud is only there. 3.x said "both sides".
      hasLocal: localFiles > 0 || Boolean(mine && !cloud),
      hasCloud: Boolean(cloud),
      needsSetup,
      linked,
      usable: cloud?.usable ?? true,
      state,
      difference,
    });
  }
  const byFolder = new Map(rows.map((row) => [row.key, row]));
  for (const group of local.profiles.filter((profile) => profile.isGroup && profile.folders.length > 0)) {
    const members = group.folders.flatMap((folder) => byFolder.get(folder) ?? []);
    const localFiles = members.reduce((sum, row) => sum + row.localFiles, 0);
    const cloudFiles = members.reduce((sum, row) => sum + row.cloudFiles, 0);
    const filled = members.filter((row) => row.localFiles + row.cloudFiles > 0);
    const difference = sumOf(filled.flatMap((row) => row.difference ?? []));
    // One member that is not known is enough for the group not to be.
    const upToDate = filled.every((row) => compared.get(row.key)?.upToDate);
    rows.push({
      key: `group:${group.id}`,
      name: group.name,
      isGroup: true,
      favorite: group.favorite,
      known: true,
      folders: group.folders,
      localFiles,
      cloudFiles,
      hasLocal: members.some((row) => row.hasLocal),
      hasCloud: members.some((row) => row.hasCloud),
      needsSetup: false,
      linked: null,
      usable: true,
      state: stateOf(localFiles, cloudFiles, remote !== null, difference, upToDate),
      difference,
    });
  }
  return rows;
}

/**
 * Everything in the cloud together, first what waits for something. 3.x put
 * "cloud only" last, under all the folders of this computer, where nobody
 * found it.
 */
const STATE_ORDER: RowState[] = ["exchange", "upload", "download", "partial", "both", "setup", "unlinked", "same", "cloud", "local", "offline", "empty"];

function stateRank(row: CloudRow): number {
  return STATE_ORDER.indexOf(row.state) + (row.hasCloud ? 0 : STATE_ORDER.length);
}

/** `order` null = favorites first, then by name, as the Home. */
export function sortRows(rows: CloudRow[], order: SortOrder | null): CloudRow[] {
  const byName = (a: CloudRow, b: CloudRow) => a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  const sorted = [...rows];
  if (!order) return sorted.sort((a, b) => Number(b.favorite) - Number(a.favorite) || byName(a, b));
  const compare: Record<SortColumn, (a: CloudRow, b: CloudRow) => number> = {
    state: (a, b) => stateRank(a) - stateRank(b),
    profile: byName,
    local: (a, b) => a.localFiles - b.localFiles,
    cloud: (a, b) => a.cloudFiles - b.cloudFiles,
  };
  const sign = order.ascending ? 1 : -1;
  // Equal rows stay in name order in both directions.
  return sorted.sort((a, b) => sign * compare[order.column](a, b) || byName(a, b));
}

/** Ticks a row. A group ticks its members, a member unticked unticks its group. */
export function toggleRow(rows: CloudRow[], checked: ReadonlySet<string>, row: CloudRow): Set<string> {
  const next = new Set(checked);
  const on = !checked.has(row.key);
  const set = (key: string, value: boolean) => (value ? next.add(key) : next.delete(key));
  set(row.key, on);
  if (row.isGroup) {
    const present = new Set(rows.map((other) => other.key));
    for (const folder of row.folders) if (present.has(folder)) set(folder, on);
  } else if (!on) {
    for (const group of rows) if (group.isGroup && group.folders.includes(row.key)) next.delete(group.key);
  }
  return next;
}

/** The box over the list: ticks all of `shown`, or none of them if they already are. */
export function toggleAll(rows: CloudRow[], checked: ReadonlySet<string>, shown: CloudRow[]): ReadonlySet<string> {
  const usable = shown.filter((row) => row.usable);
  const on = usable.some((row) => !checked.has(row.key));
  return usable.reduce((now, row) => (now.has(row.key) === on ? now : toggleRow(rows, now, row)), checked);
}

export interface Ticks {
  checked: ReadonlySet<string>;
  /** The last row clicked without Shift: a range starts here. */
  anchor: string | null;
  /** What was ticked after that click: a second Shift+click corrects the range. */
  base: ReadonlySet<string>;
}

export const NO_TICKS: Ticks = { checked: new Set(), anchor: null, base: new Set() };

/**
 * A click on a row: it ticks or unticks it. With Shift it ticks all the rows
 * of `shown` from the last one clicked to this one, as in the Home; what was
 * ticked outside the range stays.
 */
export function clickRow(rows: CloudRow[], shown: CloudRow[], ticks: Ticks, row: CloudRow, shift: boolean): Ticks {
  const from = shift ? shown.findIndex((other) => other.key === ticks.anchor) : -1;
  if (from < 0) {
    const checked = toggleRow(rows, ticks.checked, row);
    return { checked, anchor: row.key, base: checked };
  }
  const to = shown.indexOf(row);
  const range = shown.slice(Math.min(from, to), Math.max(from, to) + 1).filter((other) => other.usable);
  const checked = range.reduce((now, other) => (now.has(other.key) ? now : toggleRow(rows, now, other)), ticks.base);
  return { ...ticks, checked };
}

/** The folders of the ticked rows that a transfer can move, each once. */
export function checkedFolders(rows: CloudRow[], checked: ReadonlySet<string>, side: "local" | "cloud"): string[] {
  const usable = new Map(rows.filter((row) => !row.isGroup).map((row) => [row.key, row]));
  const folders = new Set(rows.filter((row) => checked.has(row.key)).flatMap((row) => row.folders));
  return [...folders].filter((folder) => {
    const row = usable.get(folder);
    return row !== undefined && row.usable && (side === "local" ? row.localFiles > 0 : row.hasCloud);
  });
}

export type StorageCheck = { state: "ok" } | { state: "warning" | "reached"; percent: number; usedGb: string; limitGb: string };

/** 3.x `_check_storage_limit_before_upload`: a warning at 80%, a stop at 100%. */
export function storageCheck(remote: CloudFolderRow[] | null, limitGb: number | null): StorageCheck {
  if (limitGb === null || limitGb <= 0 || !remote) return { state: "ok" };
  const used = remote.reduce((sum, row) => sum + row.size, 0) / 1024 ** 3;
  const percent = (used / limitGb) * 100;
  if (percent < 80) return { state: "ok" };
  return {
    state: percent >= 100 ? "reached" : "warning",
    percent: Math.floor(percent),
    usedGb: used.toFixed(2),
    limitGb: String(limitGb),
  };
}
