import { describe, expect, it } from "vitest";
import type { CloudFolderRow, CloudLocalView } from "../api/types";
import { checkedFolders, cloudRows, sortRows, storageCheck, toggleRow } from "./cloudTable";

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

describe("sortRows", () => {
  const rows = cloudRows(local, [folder("Beta_", 4), folder("Far", 1)], { showAll: false });
  it("puts favorites first, then the names", () => {
    expect(sortRows(rows, null).map((row) => row.name)).toEqual(["Beta:", "Alpha", "Far", "Orphan", "Pack"]);
  });
  it("sorts by state: both sides, only the cloud, only this computer", () => {
    expect(sortRows(rows, { column: "state", ascending: true }).map((row) => row.name)).toEqual([
      "Beta:",
      "Pack",
      "Far",
      "Alpha",
      "Orphan",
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
