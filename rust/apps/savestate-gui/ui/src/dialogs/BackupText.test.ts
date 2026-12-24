// @vitest-environment happy-dom
import { act, createElement, type ReactElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Service } from "../api/service";
import type { BackupRow, ProfileRow } from "../api/types";
import { formatDateTime } from "../common/format";
import type { MessageOptions } from "./Dialog";
import { ManageBackupsDialog } from "./ManageBackupsDialog";
import { RestoreDialog } from "./RestoreDialog";

const PROFILE = { id: "p1", name: "Tom & Comet", isGroup: false } as ProfileRow;
const NOTE = "Before the last boss,\nwith every lantern lit";

const backup = (fileName: string, time: string, more: Partial<BackupRow> = {}): BackupRow => ({
  path: `C:\\Backups\\${fileName}`,
  fileName,
  time,
  size: 1536,
  locked: false,
  note: null,
  ...more,
});
// The profile was renamed: its files have the old name.
const BACKUPS = [
  backup("Backup_Old Name_20261212_092000.zip", "2026-12-12T09:20:00"),
  backup("Backup_Old Name_20261211_180500.zip", "2026-12-11T18:05:00", { size: 5 * 1024 * 1024, locked: true, note: NOTE }),
];

describe("the backups in Restore Backup and Manage Backups", () => {
  let root: Root;
  const service = {
    listBackups: async () => BACKUPS,
    restoreDisk: async () => null,
    deleteBackups: vi.fn(async () => ({ failed: [] })),
  };
  const show = (dialog: ReactElement) => act(async () => root.render(dialog));
  const rows = () => [...document.querySelectorAll<HTMLElement>("[role=option]")];
  const part = (row: HTMLElement, selector: string) => row.querySelector<HTMLElement>(selector);

  beforeEach(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    const place = document.createElement("div");
    document.body.replaceChildren(place);
    root = createRoot(place);
  });
  afterEach(() => act(async () => root.unmount()));

  const showManage = (ask: (options: MessageOptions) => Promise<string | null>) =>
    show(createElement(ManageBackupsDialog, { service: service as unknown as Service, profile: PROFILE, ask, onClose: () => {} }));
  const showRestore = () =>
    show(createElement(RestoreDialog, { service: service as unknown as Service, profile: PROFILE, onDone: () => {} }));

  it.each([
    ["Restore Backup", showRestore, ".item-size"],
    ["Manage Backups", () => showManage(async () => null), ".col-size"],
  ])("%s: date, size and note, the file name only in the hint", async (_, open, size) => {
    await open();
    const [newest, older] = rows();
    expect(part(newest, ".item-date")?.textContent).toBe(formatDateTime("2026-12-12T09:20:00"));
    expect(part(newest, size)?.textContent).toBe("1.5 KB");
    expect(part(newest, ".item-text")).toBeNull();
    expect(part(older, size)?.textContent).toBe("5.0 MB");
    expect(part(older, ".item-text")?.textContent).toBe(NOTE);
    expect(part(older, ".item-note")?.title).toBe(NOTE);
    for (const [index, row] of rows().entries()) {
      expect(row.textContent).not.toContain("Backup_");
      expect(row.title).toContain(BACKUPS[index].fileName);
    }
  });

  it("asks before deleting with the name of the profile and the date", async () => {
    const ask = vi.fn<(options: MessageOptions) => Promise<string>>().mockResolvedValue("yes");
    await showManage(ask);
    await act(async () => void rows()[0].dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));
    await act(async () => document.querySelector<HTMLElement>("[data-pad-key='View/Select']")?.click());
    const { text } = ask.mock.calls[0][0];
    expect(text).toContain(`Tom &amp; Comet (${formatDateTime("2026-12-12T09:20:00")})`);
    expect(text).not.toContain("Backup_");
    expect(service.deleteBackups).toHaveBeenCalledWith("p1", [BACKUPS[0].path]);
  });
});
