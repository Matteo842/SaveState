// cloudTable.ts — the rows of "Available Backups" (3.x cloud_panel.py
// `_repopulate_table`): the backup folders of this computer and those in
// the cloud, side by side. Pure functions, tested in cloudTable.test.ts.

import type { CloudFolderRow, CloudLocalView } from "../api/types";

/**
 * What a row says in words. The service gives the number of backups of each
 * side, not whether they are the same files: "up to date" cannot be said, so
 * no state says it.
 */
export type RowState =
  /** Downloaded, but no profile on this computer can use it yet. */
  | "setup"
  /** Some backup of this computer is surely not in the cloud. */
  | "upload"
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
  /** false: a cloud folder with a name this system cannot use. */
  usable: boolean;
  state: RowState;
  /** Of `folders`, how many have a backup that is surely not in the cloud. */
  missing: number;
}

export interface RowOptions {
  /** Also the empty folders that no profile has. */
  showAll: boolean;
  needsSetup?: ReadonlySet<string>;
  /** The time of the newest backup here, by folder, where it is known. */
  newestHere?: ReadonlyMap<string, string>;
  /** "Limit backups per profile" of the cloud settings; null = off. */
  cloudKeeps?: number | null;
}

export type SortColumn = "state" | "profile" | "local" | "cloud";

export interface SortOrder {
  column: SortColumn;
  ascending: boolean;
}

/** The digits of `Backup_<folder>_YYYYMMDD_HHMMSS.zip`; null for another name. */
function stampOf(name: string | null, folder: string): string | null {
  const start = `Backup_${folder}_`;
  const stamp = name?.startsWith(start) ? /^(\d{8})_(\d{6})\.zip$/.exec(name.slice(start.length)) : null;
  return stamp && stamp[1] + stamp[2];
}

/**
 * Is there a backup here that is not in the cloud? Only what can be proved:
 * more backups here than there, or the newest one here is later than the
 * newest one there. false = not known, never "everything is there".
 */
function surelyMissing(folder: string, here: number, cloud: CloudFolderRow | undefined, options: RowOptions): boolean {
  if (here === 0) return false;
  if (!cloud || cloud.backups === 0) return true;
  // Above the limit of the settings the oldest ones stay here on purpose.
  const full = Boolean(options.cloudKeeps) && cloud.backups >= Number(options.cloudKeeps);
  if (here > cloud.backups && !full) return true;
  const newest = options.newestHere?.get(folder)?.replace(/\D/g, "").slice(0, 14);
  const newestThere = stampOf(cloud.newest, folder);
  return newest?.length === 14 && newestThere !== null && newest > newestThere;
}

/** `remote` null = not connected: only this computer is known. */
export function cloudRows(local: CloudLocalView, remote: CloudFolderRow[] | null, options: RowOptions): CloudRow[] {
  const here = new Map(local.folders.map((row) => [row.folder, row]));
  const there = new Map((remote ?? []).map((row) => [row.name, row]));
  const owners = new Map(
    local.profiles.filter((profile) => !profile.isGroup).flatMap((profile) => profile.folders.map((folder) => [folder, profile])),
  );
  const rows: CloudRow[] = [];
  for (const folder of new Set([...here.keys(), ...there.keys()])) {
    const mine = here.get(folder);
    const cloud = there.get(folder);
    const owner = owners.get(folder);
    const localFiles = mine?.backups ?? 0;
    // Empty folders of deleted profiles only with "Show empty folders".
    if (!options.showAll && !owner && !cloud && localFiles === 0) continue;
    const needsSetup = localFiles > 0 && Boolean(mine?.needsSetup || options.needsSetup?.has(folder));
    const missing = remote !== null && surelyMissing(folder, localFiles, cloud, options);
    let state: RowState = "both";
    if (needsSetup) state = "setup";
    else if (localFiles === 0 && !cloud?.backups) state = "empty";
    else if (remote === null) state = "offline";
    else if (localFiles === 0) state = "cloud";
    else if (!cloud?.backups) state = "local";
    else if (missing) state = "upload";
    rows.push({
      key: folder,
      name: owner?.name ?? folder,
      isGroup: false,
      favorite: owner?.favorite ?? false,
      known: Boolean(owner),
      folders: [folder],
      localFiles,
      cloudFiles: cloud?.backups ?? 0,
      // An empty folder left on this computer is not a backup: what is in
      // the cloud is only there. 3.x said "both sides".
      hasLocal: localFiles > 0 || Boolean(mine && !cloud),
      hasCloud: Boolean(cloud),
      needsSetup,
      usable: cloud?.usable ?? true,
      state,
      missing: Number(missing),
    });
  }
  const byFolder = new Map(rows.map((row) => [row.key, row]));
  for (const group of local.profiles.filter((profile) => profile.isGroup && profile.folders.length > 0)) {
    const members = group.folders.flatMap((folder) => byFolder.get(folder) ?? []);
    const localFiles = members.reduce((sum, row) => sum + row.localFiles, 0);
    const cloudFiles = members.reduce((sum, row) => sum + row.cloudFiles, 0);
    const missing = members.reduce((sum, row) => sum + row.missing, 0);
    let state: RowState = "both";
    if (localFiles + cloudFiles === 0) state = "empty";
    else if (remote === null) state = "offline";
    else if (localFiles === 0) state = "cloud";
    else if (cloudFiles === 0) state = "local";
    else if (missing > 0) state = "upload";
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
      usable: true,
      state,
      missing,
    });
  }
  return rows;
}

/**
 * Everything in the cloud together, first what waits for an upload. 3.x put
 * "cloud only" last, under all the folders of this computer, where nobody
 * found it.
 */
const STATE_ORDER: RowState[] = ["upload", "both", "setup", "cloud", "local", "offline", "empty"];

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
