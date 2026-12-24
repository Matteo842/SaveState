import { describe, expect, it } from "vitest";
import type { CloudFolderRow, CloudLocalView } from "../api/types";
import { checkedFolders, clickRow, cloudRows, NO_TICKS, sortRows, storageCheck, toggleAll, toggleRow } from "./cloudTable";

const local: CloudLocalView = {
  folders: [
    { folder: "Alpha", backups: 3, needsSetup: false },
    { folder: "Beta_", backups: 1, needsSetup: false },
    { folder: "Old", backups: 0, needsSetup: false },
    { folder: "Orphan", backups: 2, needsSetup: true },
  ],
  profiles: [
    { id: "1", name: "Alpha", favorite: false, folders: ["Alpha"], isGroup: false },
    { id: "2", name: "Beta:", favorite: true, folders: ["Beta_"], isGroup: false },
    { id: "3", name: "Pack", favorite: false, folders: ["Alpha", "Beta_"], isGroup: true },
    { id: "4", name: "Empty pack", favorite: false, folders: [], isGroup: true },
  ],
};
const folder = (name: string, backups: number, size = 0, usable = true): CloudFolderRow => ({
  name,
  backups,
  size,
  newest: null,
  profile: null,
  usable,
});

describe("cloudRows", () => {
  it("joins the two sides by folder and names the row after its profile", () => {
    const rows = cloudRows(local, [folder("Beta_", 4), folder("Far", 1)], { showAll: false });
    expect(rows.map((row) => row.name)).toEqual(["Alpha", "Beta:", "Orphan", "Far", "Pack"]);
    expect(rows[1]).toMatchObject({ localFiles: 1, cloudFiles: 4, hasLocal: true, hasCloud: true, favorite: true });
    expect(rows[3]).toMatchObject({ known: false, hasLocal: false, hasCloud: true });
    expect(rows[4]).toMatchObject({ isGroup: true, localFiles: 4, cloudFiles: 4 });
  });
  it("says only in the cloud when the folder of this computer is empty", () => {
    const old = (remote: CloudFolderRow[]) => cloudRows(local, remote, { showAll: true }).find((row) => row.key === "Old");
    expect(old([folder("Old", 2)])).toMatchObject({ localFiles: 0, cloudFiles: 2, hasLocal: false, hasCloud: true });
    expect(old([])).toMatchObject({ hasLocal: true, hasCloud: false });
  });
  it("shows empty unknown folders only when asked", () => {
    expect(cloudRows(local, null, { showAll: true }).some((row) => row.name === "Old")).toBe(true);
    expect(cloudRows(local, null, { showAll: false }).some((row) => row.name === "Old")).toBe(false);
  });
  it("marks what still needs a profile, also when only this session knows it", () => {
    const rows = cloudRows(local, null, { showAll: false, needsSetup: new Set(["Alpha"]) });
    expect(rows.filter((row) => row.needsSetup).map((row) => row.key)).toEqual(["Alpha", "Orphan"]);
  });
});

describe("what a row says", () => {
  const named = (name: string, backups: number, stamp: string): CloudFolderRow => ({ ...folder(name, backups), newest: `Backup_${name}_${stamp}.zip` });
  const states = (remote: CloudFolderRow[] | null, options = {}) =>
    Object.fromEntries(cloudRows(local, remote, { showAll: true, ...options }).map((row) => [row.name, row.state]));

  it("says nothing about the cloud without a connection", () => {
    expect(states(null)).toEqual({ Alpha: "offline", "Beta:": "offline", Old: "empty", Orphan: "setup", Pack: "offline" });
  });
  it("tells what is on one side only", () => {
    expect(states([folder("Beta_", 0), folder("Far", 2), folder("Bare", 0)])).toEqual({
      Alpha: "local",
      "Beta:": "local",
      Old: "empty",
      Orphan: "setup",
      Far: "cloud",
      Bare: "empty",
      Pack: "local",
    });
  });
  it("asks for an upload when there are more backups here than in the cloud", () => {
    expect(states([folder("Alpha", 2)])).toMatchObject({ Alpha: "upload", Pack: "upload" });
    const pack = cloudRows(local, [folder("Alpha", 3)], { showAll: false }).find((row) => row.isGroup);
    expect(pack).toMatchObject({ state: "upload", missing: 1 });
  });
  it("never takes equal or bigger numbers for the same files", () => {
    expect(states([folder("Alpha", 3), folder("Beta_", 9)])).toMatchObject({ Alpha: "both", "Beta:": "both", Pack: "both" });
  });
  it("asks for an upload when the newest backup is only here, whatever the numbers", () => {
    const newestHere = new Map([["Alpha", "2026-12-24T10:00:01"]]);
    const alpha = (stamp: string) => states([named("Alpha", 9, stamp)], { newestHere }).Alpha;
    expect(alpha("20261224_100000")).toBe("upload");
    // The newest one is there: the older ones are not known.
    expect(alpha("20261224_100001")).toBe("both");
    expect(alpha("20261225_000000")).toBe("both");
    // A name that is not ours proves nothing.
    expect(states([{ ...folder("Alpha", 9), newest: "Backup_Other_20200101_000000.zip" }], { newestHere }).Alpha).toBe("both");
  });
  it("does not ask for the old ones that the limit of the cloud leaves out", () => {
    expect(states([folder("Alpha", 2)], { cloudKeeps: 2 }).Alpha).toBe("both");
    expect(states([folder("Alpha", 1)], { cloudKeeps: 2 }).Alpha).toBe("upload");
  });
});

describe("sortRows", () => {
  const rows = cloudRows(local, [folder("Beta_", 4), folder("Far", 1)], { showAll: false });
  it("puts favorites first, then the names", () => {
    expect(sortRows(rows, null).map((row) => row.name)).toEqual(["Beta:", "Alpha", "Far", "Orphan", "Pack"]);
  });
  it("sorts by state: first all that is in the cloud, then only this computer", () => {
    expect(sortRows(rows, { column: "state", ascending: true }).map((row) => row.name)).toEqual([
      "Pack",
      "Beta:",
      "Far",
      "Orphan",
      "Alpha",
    ]);
  });
  it("sorts by the number of files, the most first when reversed", () => {
    expect(sortRows(rows, { column: "local", ascending: false })[0].name).toBe("Pack");
  });
});

describe("selection", () => {
  const rows = cloudRows(local, [folder("Beta_", 4), folder("CON", 1, 0, false)], { showAll: false });
  const pack = rows.find((row) => row.isGroup)!;
  const alpha = rows.find((row) => row.key === "Alpha")!;
  it("a group ticks its members and loses its tick with them", () => {
    const all = toggleRow(rows, new Set(), pack);
    expect([...all].sort()).toEqual(["Alpha", "Beta_", "group:3"]);
    expect([...toggleRow(rows, all, alpha)]).toEqual(["Beta_"]);
    expect(toggleRow(rows, all, pack).size).toBe(0);
  });
  it("ticks what is shown, then nothing", () => {
    const all = toggleAll(rows, new Set(["Orphan"]), rows);
    expect([...all].sort()).toEqual(["Alpha", "Beta_", "Orphan", "group:3"]);
    expect(toggleAll(rows, all, rows).size).toBe(0);
    // With a search only the rows on screen change.
    expect([...toggleAll(rows, new Set(["Orphan"]), [alpha])].sort()).toEqual(["Alpha", "Orphan"]);
  });
  it("Shift ticks from the last row clicked to this one, in both directions", () => {
    const five: CloudLocalView = {
      folders: ["A", "B", "C", "D", "E"].map((name) => ({ folder: name, backups: 1, needsSetup: false })),
      profiles: [],
    };
    const list = sortRows(cloudRows(five, [folder("D", 1, 0, false)], { showAll: false }), null);
    const click = (ticks: typeof NO_TICKS, key: string, shift = false) =>
      clickRow(list, list, ticks, list.find((row) => row.key === key)!, shift);
    const ticked = (ticks: typeof NO_TICKS) => [...ticks.checked].sort().join("");
    // "D" has a name this system cannot use: never ticked.
    const down = click(click(NO_TICKS, "B"), "E", true);
    expect(ticked(down)).toBe("BCE");
    // A second Shift+click corrects the range, on the other side too.
    expect(ticked(click(down, "C", true))).toBe("BC");
    expect(ticked(click(down, "A", true))).toBe("AB");
    // What was ticked before stays.
    expect(ticked(click(click(click(NO_TICKS, "A"), "C"), "E", true))).toBe("ACE");
    // Nothing to start from, or not on screen any more: a normal click.
    expect(ticked(click(NO_TICKS, "C", true))).toBe("C");
    expect(ticked(clickRow(list, list.slice(2), click(NO_TICKS, "A"), list[2], true))).toBe("AC");
  });
  it("moves each folder once, and only what that side has", () => {
    const all = toggleRow(rows, new Set(["CON"]), pack);
    expect(checkedFolders(rows, all, "local").sort()).toEqual(["Alpha", "Beta_"]);
    // A name this system cannot use is never sent to the engine.
    expect(checkedFolders(rows, all, "cloud")).toEqual(["Beta_"]);
  });
});

describe("storageCheck", () => {
  const gb = 1024 ** 3;
  it("warns at 80% and stops at 100%", () => {
    expect(storageCheck([folder("a", 1, 7.9 * gb)], 10).state).toBe("ok");
    expect(storageCheck([folder("a", 1, 8.5 * gb)], 10)).toEqual({
      state: "warning",
      percent: 85,
      usedGb: "8.50",
      limitGb: "10",
    });
    expect(storageCheck([folder("a", 1, 10 * gb)], 10).state).toBe("reached");
  });
  it("says nothing without a limit or a connection", () => {
    expect(storageCheck([folder("a", 1, 100 * gb)], null).state).toBe("ok");
    expect(storageCheck(null, 1).state).toBe("ok");
  });
});
