import { describe, expect, it } from "vitest";
import type { CloudComparedRow, CloudDifference, CloudFolderRow, CloudLocalView } from "../api/types";
import { checkedFolders, clickRow, cloudRows, NO_TICKS, sortRows, storageCheck, toggleAll, toggleRow } from "./cloudTable";

const local: CloudLocalView = {
  folders: [
    { folder: "Alpha", backups: 3, needsSetup: false },
    { folder: "Beta_", backups: 1, needsSetup: false },
    { folder: "Old", backups: 0, needsSetup: false },
    { folder: "Orphan", backups: 2, needsSetup: true },
  ],
  profiles: [
    { id: "1", name: "Alpha", favorite: false, folders: ["Alpha"], isGroup: false, emulator: false },
    { id: "2", name: "Beta:", favorite: true, folders: ["Beta_"], isGroup: false, emulator: false },
    { id: "3", name: "Pack", favorite: false, folders: ["Alpha", "Beta_"], isGroup: true, emulator: false },
    { id: "4", name: "Empty pack", favorite: false, folders: [], isGroup: true, emulator: false },
  ],
  compared: null,
};
const NOTHING: CloudDifference = { toUpload: 0, toDownload: 0, different: 0, noRoom: 0, held: 0, leftOut: 0, olderInCloud: 0, unsure: 0 };
/** As the engine answers: without numbers the folder is up to date. */
const found = (name: string, numbers: Partial<CloudDifference> = {}): CloudComparedRow => {
  const all = { ...NOTHING, ...numbers };
  const { leftOut, olderInCloud, ...doubts } = all;
  void leftOut;
  void olderInCloud;
  return { folder: name, ...all, upToDate: Object.values(doubts).every((count) => count === 0) };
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
  it("says which profiles have no game in RomM", () => {
    const states = (linked: ReadonlySet<string> | null) =>
      cloudRows(local, [folder("Far", 1)], { showAll: true, linked }).map((row) => [row.name, row.linked, row.state]);
    expect(states(new Set(["Alpha"]))).toEqual([
      ["Alpha", true, "local"],
      ["Beta:", false, "unlinked"],
      ["Old", null, "empty"],
      ["Orphan", false, "setup"],
      ["Far", null, "cloud"],
      ["Pack", null, "local"],
    ]);
    expect(states(null).every(([, linked]) => linked === null)).toBe(true);
  });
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
  const both = [folder("Alpha", 3), folder("Beta_", 9)];
  const list = (remote: CloudFolderRow[] | null, compared: CloudComparedRow[] | null) =>
    cloudRows({ ...local, compared }, remote, { showAll: true });
  const states = (remote: CloudFolderRow[] | null, compared: CloudComparedRow[] | null = null) =>
    Object.fromEntries(list(remote, compared).map((row) => [row.name, row.state]));

  it("says nothing about the cloud without a connection, also with an old listing", () => {
    const expected = { Alpha: "offline", "Beta:": "offline", Old: "empty", Orphan: "setup", Pack: "offline" };
    expect(states(null)).toEqual(expected);
    expect(states(null, [found("Alpha"), found("Beta_")])).toEqual(expected);
    expect(list(null, [found("Alpha")])[0].difference).toBeNull();
  });
  it("tells what is on one side only", () => {
    const compared = [found("Alpha", { toUpload: 3 }), found("Beta_", { toUpload: 1 }), found("Far", { toDownload: 2 })];
    expect(states([folder("Beta_", 0), folder("Far", 2), folder("Bare", 0)], compared)).toEqual({
      Alpha: "local",
      "Beta:": "local",
      Old: "empty",
      Orphan: "setup",
      Far: "cloud",
      Bare: "empty",
      Pack: "local",
    });
  });
  it("never says up to date without the word of the engine", () => {
    // Equal numbers prove nothing.
    expect(states(both)).toMatchObject({ Alpha: "both", "Beta:": "both", Pack: "both" });
    expect(states(both, [])).toMatchObject({ Alpha: "both", "Beta:": "both", Pack: "both" });
    // One member that is not known: the group is not known.
    expect(states(both, [found("Alpha")])).toMatchObject({ Alpha: "same", "Beta:": "both", Pack: "both" });
    for (const doubt of [{ unsure: 1 }, { different: 1 }]) {
      expect(states(both, [found("Alpha", doubt), found("Beta_")])).toMatchObject({ Alpha: "both", Pack: "both" });
    }
  });
  it("says up to date, whatever old backups are on one side only", () => {
    const compared = [found("Alpha", { leftOut: 1 }), found("Beta_", { olderInCloud: 8 })];
    expect(states(both, compared)).toMatchObject({ Alpha: "same", "Beta:": "same", Pack: "same" });
  });
  it("says what waits, in one way or both", () => {
    expect(states(both, [found("Alpha", { toUpload: 2 }), found("Beta_", { toDownload: 1 })])).toMatchObject({
      Alpha: "upload",
      "Beta:": "download",
      Pack: "exchange",
    });
    expect(states(both, [found("Alpha", { toUpload: 1, toDownload: 1, unsure: 1 })]).Alpha).toBe("exchange");
  });
  it("tells what Upload would leave here", () => {
    for (const reason of [{ noRoom: 2 }, { held: 1 }]) {
      expect(states(both, [found("Alpha", reason), found("Beta_")])).toMatchObject({ Alpha: "partial", Pack: "partial" });
    }
    expect(states(both, [found("Alpha", { noRoom: 2, toUpload: 1 })]).Alpha).toBe("upload");
  });
  it("sums the members of a group, also the ones not in the cloud yet", () => {
    const compared = [found("Alpha", { toUpload: 3 }), found("Beta_", { toUpload: 1, toDownload: 2 })];
    const pack = list([folder("Beta_", 3)], compared).find((row) => row.isGroup);
    expect(pack).toMatchObject({ state: "exchange", difference: { toUpload: 4, toDownload: 2 } });
  });
});

describe("sortRows", () => {
  const compared = [found("Alpha", { toUpload: 3 }), found("Beta_"), found("Far", { toDownload: 1 })];
  const rows = cloudRows({ ...local, compared }, [folder("Beta_", 4), folder("Far", 1)], { showAll: false });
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
      compared: null,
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
