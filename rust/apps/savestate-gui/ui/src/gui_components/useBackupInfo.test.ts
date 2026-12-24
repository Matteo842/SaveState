// @vitest-environment happy-dom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProfileRow } from "../api/types";
import { NO_SELECTION, ProfileListManager } from "./ProfileListManager";
import { everyAge } from "./useBackupInfo";

const row = (id: string, lastBackup: string | null): ProfileRow => ({
  id,
  name: id,
  isGroup: false,
  favorite: false,
  note: null,
  icon: null,
  backupCount: lastBackup ? 5 : 0,
  lastBackup,
  members: [],
  unsupported: null,
  listError: null,
});

describe("the Backup Info column", () => {
  let root: Root;
  const nothing = () => {};
  const show = (rows: ProfileRow[], counting = false) =>
    act(async () =>
      root.render(
        createElement(ProfileListManager, {
          rows,
          counting,
          selection: NO_SELECTION,
          onSelectionChange: nothing,
          onToggleFavorite: nothing,
          onOpen: nothing,
          iconFor: () => null,
          onDelete: nothing,
          onNoteHover: nothing,
          onNoteClick: nothing,
          onScroll: nothing,
        }),
      ),
    );
  const cells = () => [...document.querySelectorAll<HTMLElement>(".profile-row .col-info")];
  const texts = () => cells().map((cell) => cell.textContent);

  beforeEach(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    vi.useFakeTimers({ now: new Date(2026, 11, 12, 10, 0, 20) });
    const place = document.createElement("div");
    document.body.replaceChildren(place);
    root = createRoot(place);
  });
  afterEach(async () => {
    await act(async () => root.unmount());
    vi.useRealTimers();
  });

  it("gets older while the window stays open", async () => {
    await show([row("Comet", "2026-12-12T09:58:00"), row("Moon Quest", null)]);
    expect(texts()).toEqual(["5 backups · 2 minutes ago", "No backups"]);
    await act(async () => vi.advanceTimersByTimeAsync(60_000));
    expect(texts()).toEqual(["5 backups · 3 minutes ago", "No backups"]);
    await act(async () => vi.advanceTimersByTimeAsync(24 * 3_600_000));
    expect(texts()[0]).toBe("5 backups · yesterday");
  });

  it("is right at once when the window comes back", async () => {
    await show([row("Comet", "2026-12-12T09:58:00")]);
    vi.setSystemTime(new Date(2026, 11, 12, 13, 0, 0));
    await act(async () => void window.dispatchEvent(new Event("focus")));
    expect(texts()).toEqual(["5 backups · 3 hours ago"]);
  });

  it("calls a backup made now just now, also at the end of the minute", async () => {
    await show([row("Comet", "2026-12-12T09:58:00")]);
    vi.setSystemTime(new Date(2026, 11, 12, 10, 0, 59));
    await show([row("Comet", "2026-12-12T10:00:59")]);
    expect(texts()).toEqual(["5 backups · just now"]);
  });

  it("has the exact date in its hint, and nothing while the backups are counted", async () => {
    const rows = [row("Comet", "2026-12-12T09:58:00"), row("Moon Quest", null)];
    await show(rows, true);
    expect(texts()).toEqual(["", ""]);
    expect(cells()[0].title).toBe("");
    await show(rows);
    expect(cells()[0].title).toMatch(/12.12.2026/);
    expect(cells()[1].title).toBe("");
  });

  it("has room for every age", () => {
    const ages = everyAge();
    expect(ages[0]).toBe("just now");
    expect(ages).toEqual(expect.arrayContaining(["59 minutes ago", "23 hours ago", "yesterday", "30 days ago"]));
    expect(ages.at(-1)).toMatch(/2026/);
    expect(new Set(ages).size).toBe(ages.length);
  });
});
