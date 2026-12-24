// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type { ProfileRow } from "../api/types";
import {
  backupInfo,
  backupInfoText,
  backupLabel,
  baseName,
  displayNameFromBackup,
  escapeHtml,
  formatAge,
  formatDateTime,
  formatSize,
  parseLocal,
} from "./format";
import { initLanguage } from "./i18n";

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

  it("writes how many backups there are and how old the last one is", () => {
    const at = "2026-12-12T09:20:00";
    const now = new Date(2026, 11, 12, 11, 30).getTime();
    const text = (overrides: Partial<ProfileRow>) => backupInfoText(backupInfo(row(overrides), now, "it-IT"));
    expect(text({ backupCount: 5, lastBackup: at })).toBe("5 backups · 2 hours ago");
    expect(text({ backupCount: 1, lastBackup: at })).toBe("1 backup · 2 hours ago");
    expect(text({})).toBe("No backups");
    expect(text({ listError: "access denied" })).toBe("Error");
    const members = [
      { id: "a", name: "A", unsupported: null },
      { id: "b", name: "B", unsupported: null },
    ];
    expect(text({ isGroup: true, members, backupCount: 3, lastBackup: at })).toBe("Group (2) · 2 hours ago");
    expect(text({ isGroup: true, members })).toBe("Group (2) · No backups");
  });

  it("keeps the exact date for the hint of the mouse", () => {
    const now = new Date(2026, 11, 12, 11, 30).getTime();
    expect(backupInfo(row({ backupCount: 5, lastBackup: "2026-12-12T09:20:00" }), now, "it-IT").exact).toBe("12/12/2026 09:20");
    expect(backupInfo(row({}), now).exact).toBeUndefined();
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

describe("the age of a backup", () => {
  const NOW = new Date(2026, 11, 12, 10, 0, 0);
  const age = (iso: string) => formatAge(iso, NOW.getTime(), "it-IT");

  it.each([
    ["2026-12-12T10:00:00", "just now"],
    ["2026-12-12T09:59:01", "just now"],
    ["2026-12-12T09:59:00", "1 minute ago"],
    ["2026-12-12T09:58:00", "2 minutes ago"],
    ["2026-12-12T09:00:01", "59 minutes ago"],
    ["2026-12-12T09:00:00", "1 hour ago"],
    ["2026-12-12T07:30:00", "2 hours ago"],
    ["2026-12-11T10:00:01", "23 hours ago"],
    ["2026-12-11T10:00:00", "yesterday"],
    ["2026-12-11T00:00:00", "yesterday"],
    ["2026-12-10T23:59:00", "2 days ago"],
    ["2026-11-12T10:00:00", "30 days ago"],
    ["2026-11-11T23:59:00", "11/11/2026"],
    ["2019-02-03T08:00:00", "03/02/2019"],
  ])("%s is %s", (iso, text) => expect(age(iso)).toBe(text));

  it("is a date when the time is in the future", () => {
    expect(age("2026-12-12T10:03:00")).toBe("12/12/2026");
    expect(age("2027-01-05T10:00:00")).toBe("05/01/2027");
    // A minute is only the clock of the Home, which is read once a minute.
    expect(age("2026-12-12T10:01:15")).toBe("just now");
  });

  it("does not break on a time it cannot read", () => {
    expect(age("yesterday")).toBe("???");
    expect(age("")).toBe("???");
  });

  describe("in the language of the program", () => {
    afterEach(async () => void (await initLanguage("en")));

    const MINUTES = ["2026-12-12T09:59:00", "2026-12-12T09:58:00", "2026-12-12T09:55:00", "2026-12-12T09:39:00"];
    it.each([
      ["it", ["1 minuto fa", "2 minuti fa", "5 minuti fa", "21 minuti fa"], "proprio ora", "ieri"],
      ["de", ["vor 1 Minute", "vor 2 Minuten", "vor 5 Minuten", "vor 21 Minuten"], "gerade eben", "gestern"],
      ["ru", ["1 минуту назад", "2 минуты назад", "5 минут назад", "21 минуту назад"], "только что", "вчера"],
      ["ja", ["1 分前", "2 分前", "5 分前", "21 分前"], "たった今", "昨日"],
      ["zh_CN", ["1分钟前", "2分钟前", "5分钟前", "21分钟前"], "刚刚", "昨天"],
    ])("%s", async (language, minutes, justNow, yesterday) => {
      await initLanguage(language);
      expect(MINUTES.map(age)).toEqual(minutes);
      expect(age("2026-12-12T10:00:00")).toBe(justNow);
      expect(age("2026-12-11T09:00:00")).toBe(yesterday);
    });
  });
});
