// cloudTable.ts — the rows of "Available Backups" (3.x cloud_panel.py
// `_repopulate_table`): the backup folders of this computer and those in
// the cloud, side by side. Pure functions, tested in cloudTable.test.ts.

import type { CloudFolderRow, CloudLocalView } from "../api/types";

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
}

export type SortColumn = "state" | "profile" | "local" | "cloud";

export interface SortOrder {
  column: SortColumn;
  ascending: boolean;
}

/** `remote` null = not connected: only this computer is known. */
export function cloudRows(
  local: CloudLocalView,
  remote: CloudFolderRow[] | null,
  options: { showAll: boolean; needsSetup?: ReadonlySet<string> },
): CloudRow[] {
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
    // Empty folders of deleted profiles only with "Show all backups".
    if (!options.showAll && !owner && !cloud && localFiles === 0) continue;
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
      needsSetup: localFiles > 0 && Boolean(mine?.needsSetup || options.needsSetup?.has(folder)),
      usable: cloud?.usable ?? true,
    });
  }
  const byFolder = new Map(rows.map((row) => [row.key, row]));
  for (const group of local.profiles.filter((profile) => profile.isGroup && profile.folders.length > 0)) {
    const members = group.folders.flatMap((folder) => byFolder.get(folder) ?? []);
    rows.push({
      key: `group:${group.id}`,
      name: group.name,
      isGroup: true,
      favorite: group.favorite,
      known: true,
      folders: group.folders,
      localFiles: members.reduce((sum, row) => sum + row.localFiles, 0),
      cloudFiles: members.reduce((sum, row) => sum + row.cloudFiles, 0),
      hasLocal: members.some((row) => row.hasLocal),
      hasCloud: members.some((row) => row.hasCloud),
      needsSetup: false,
      usable: true,
    });
  }
  return rows;
}

/**
 * Everything in the cloud together, first what is on both sides. 3.x put
 * "cloud only" last, under all the folders of this computer, where nobody
 * found it.
 */
function stateRank(row: CloudRow): number {
  if (row.hasCloud) return row.hasLocal ? 0 : 1;
  return row.hasLocal ? 2 : 3;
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
