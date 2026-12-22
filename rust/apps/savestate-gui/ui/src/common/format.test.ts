import { describe, expect, it } from "vitest";
import type { ProfileRow } from "../api/types";
import {
  backupInfo,
  backupLabel,
  baseName,
  displayNameFromBackup,
  escapeHtml,
  formatDateTime,
  formatSize,
  parseLocal,
} from "./format";

function row(overrides: Partial<ProfileRow>): ProfileRow {
  return {
    id: "p1",
    name: "Hollow Lantern",
    isGroup: false,
    favorite: false,
    note: null,
    icon: null,
    backupCount: 0,
    lastBackup: null,
    members: [],
    unsupported: null,
    listError: null,
    ...overrides,
  };
}

describe("format", () => {
  it("keeps a profile name from becoming markup", () => {
    expect(escapeHtml(`Tom & <b>"Jerry"</b>`)).not.toMatch(/[<>"]/);
    expect(escapeHtml("Tom & Jerry")).toBe("Tom &amp; Jerry");
  });
  it("reads local ISO times without a time zone", () => {
    const date = parseLocal("2026-12-12T09:20:05");
    expect(date?.getHours()).toBe(9);
    expect(date?.getMinutes()).toBe(20);
    expect(parseLocal("yesterday")).toBeNull();
  });

  it("formats dates like the 3.4 Home on an Italian system", () => {
    expect(formatDateTime("2026-12-12T09:20:00", "it-IT")).toBe("12/12/2026 09:20");
  });

  it("writes Backup Info like profile_list_manager.py", () => {
    const at = "2026-12-12T09:20:00";
    expect(backupInfo(row({ backupCount: 5, lastBackup: at }), "it-IT")).toBe(
      "Backups: 5 | Last: 12/12/2026 09:20",
    );
    expect(backupInfo(row({ backupCount: 1, lastBackup: at }), "it-IT")).toBe(
      "Backup: 1 | Last: 12/12/2026 09:20",
    );
    expect(backupInfo(row({}))).toBe("No backups");
    const members = [
      { id: "a", name: "A", unsupported: null },
      { id: "b", name: "B", unsupported: null },
    ];
    expect(backupInfo(row({ isGroup: true, members, backupCount: 3, lastBackup: at }), "it-IT")).toBe(
      "Group (2) | Last: 12/12/2026 09:20",
    );
    expect(backupInfo(row({ isGroup: true, members }))).toBe("Group (2 profiles)");
  });

  it("cleans backup file names like core_logic", () => {
    expect(displayNameFromBackup("Backup_Hollow Lantern_20261212_092000.zip")).toBe("Backup_Hollow Lantern");
    expect(displayNameFromBackup("odd.zip")).toBe("odd");
    expect(backupLabel("Backup_X_20261212_092000.zip", "2026-12-12T09:20:00", "it-IT")).toBe(
      "Backup_X (12/12/2026 09:20)",
    );
  });

  it("formats sizes and base names", () => {
    expect(formatSize(512)).toBe("0.5 KB");
    expect(formatSize(1536)).toBe("1.5 KB");
    expect(formatSize(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(baseName("C:\\Backups\\X\\b.zip")).toBe("b.zip");
    expect(baseName("/home/x/a.zip")).toBe("a.zip");
  });
});
