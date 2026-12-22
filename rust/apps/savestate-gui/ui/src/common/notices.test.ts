import { describe, expect, it } from "vitest";
import type { ProfileOutcome, ShortcutBackupView } from "../api/types";
import { intervalParts, processNames, toEdit } from "../gui_components/AutoBackupBox";
import { backupProblem, cloudProblem, keptLine, noticeText, skippedTexts } from "./notices";

function outcome(profile: string, change: Partial<ProfileOutcome> = {}): ProfileOutcome {
  return {
    profile,
    status: "done",
    code: null,
    message: null,
    details: [],
    sizes: [],
    notes: [],
    archive: null,
    kept: 3,
    maxBackups: 5,
    files: null,
    bytes: null,
    ...change,
  };
}

function shortcut(change: Partial<ShortcutBackupView>) {
  const result = { requested: "Alpha", profile: "Alpha", ok: true, error: null, report: null, ...change };
  return noticeText({ notice: { kind: "shortcut", result } });
}

describe("notification texts", () => {
  it("says how many backups are kept", () => {
    expect(keptLine("Alpha", 3, 5)).toBe("Alpha · 3 of 5 backups kept");
    // More than the limit (a lower limit was just set): no "7 of 5".
    expect(keptLine("Alpha", 7, 5)).toBe("Alpha · 7 backups kept");
    expect(keptLine("Alpha", null, 5)).toBe("Backup completed for 'Alpha'.");
  });

  it("names the problem in one line, and never shows the words of the engine", () => {
    expect(backupProblem("Alpha", { code: "pathsMissing" })).toBe("Alpha: save folder not found.");
    expect(backupProblem("Alpha", { code: "tooBig" })).toContain("Alpha: The saves are larger than the size limit.");
  });

  it("tells which save folders disappeared, in one notification", () => {
    const text = (driveAway: boolean, partly: boolean, ...names: string[]) =>
      noticeText({ notice: { kind: "savesMissing", driveAway, profiles: names.map((name) => ({ name, partly })) } });
    const wait = "\nAutomatic backup waits until the saves are back. The backups already made stay.";
    expect(text(false, false, "Alpha")).toEqual({
      ok: false,
      title: "Save Folder Not Found",
      message: `Alpha: save folder not found.${wait}`,
    });
    expect(text(false, true, "Alpha").message).toBe(`Alpha: not all of its save folders were found.${wait}`);
    expect(text(true, false, "Alpha").title).toBe("Save Drive Not Connected");
    expect(text(true, false, "Alpha").message).toContain("not been connected for a week");
    // Many together: a few names, then a number.
    expect(text(false, false, "A", "B", "C", "D", "E", "F", "G").message).toBe(
      `The save folders of these profiles were not found: A, B, C, D, E and 2 more.${wait}`,
    );
  });

  it("tells the result of a shortcut", () => {
    const report = (...results: ProfileOutcome[]) => ({ results, cancelled: false });
    expect(shortcut({ report: report(outcome("Alpha")) })).toEqual({
      ok: true,
      title: "Backup Complete",
      message: "Alpha · 3 of 5 backups kept",
    });
    const error = { code: "unknownProfile", message: "no profile", details: [] };
    expect(shortcut({ profile: null, ok: false, error }).message).toBe("Profile not found: Alpha");
    // Not "Automatic backup failed": it was a shortcut.
    const failed = outcome("Alpha", { status: "failed", code: "savesInUse", message: "why" });
    expect(shortcut({ ok: false, report: report(failed) }).message).toBe(
      "Alpha: The saves are in use, so nothing was restored. Close the game, then try again.",
    );
    // A group, also one with a single member.
    expect(shortcut({ report: report(outcome("Beta")) }).message).toContain("1/1 profiles");
    const mixed = shortcut({ ok: false, report: report(outcome("Beta"), outcome("Gamma", { status: "skipped" })) });
    expect(mixed.ok).toBe(false);
    expect(mixed.message).toContain("Failed: Gamma");
  });

  // 3.x called it "Automatic Backup Failed": the backup is there, only its
  // copy in the cloud is missing.
  it("differs from 3.x: a missing upload is not a failed backup", () => {
    const error = { code: "cloudLoginNeeded", message: "" };
    const text = noticeText({ notice: { kind: "uploadFailed", profile: "Alpha", provider: "webdav", error } });
    expect(text.title).toBe("Alpha");
    expect(text.message).toContain("WebDAV is not connected");
  });

  it("explains what the cloud misses", () => {
    expect(cloudProblem("ftp", "cloudNotConfigured")).toContain("FTP server is not configured");
    expect(cloudProblem("smb", "cloudServer")).toContain("answered with an error");
  });
});

describe("profiles left out of a restore of several", () => {
  // 3.x wrote "no backups" for every reason.
  it("differs from 3.x: says the real reason", () => {
    const skipped = (profile: string, code: string) => outcome(profile, { status: "skipped", code });
    expect(skippedTexts([])).toEqual([]);
    expect(
      skippedTexts([skipped("A", "noBackup"), skipped("B", "xemuRunning"), skipped("C", "noBackup"), skipped("D", "pathsMissing")]),
    ).toEqual([
      "Skipped (no backups): A, C",
      "Skipped (xemu is open, close it first): B",
      "Skipped (cannot be restored now, see the log): D",
    ]);
  });
});

describe("automatic backup values", () => {
  it("shows the interval in the largest whole unit", () => {
    expect(intervalParts(2880)).toEqual({ value: 2, unit: 1440 });
    expect(intervalParts(120)).toEqual({ value: 2, unit: 60 });
    expect(intervalParts(90)).toEqual({ value: 90, unit: 1 });
  });

  it("saves the names and the minutes", () => {
    expect(processNames(" A.exe, ,B.exe ")).toEqual(["A.exe", "B.exe"]);
    const draft = { enabled: true, mode: "interval_fixed", intervalValue: 3, intervalUnit: 60, processText: "", syncOnline: false };
    expect(toEdit({ ...draft, mode: "interval_fixed" })).toMatchObject({ intervalMinutes: 180, processNames: [] });
  });
});
