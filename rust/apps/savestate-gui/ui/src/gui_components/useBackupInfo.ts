// useBackupInfo.ts — the texts of the Backup Info column of the Home
// ("5 backups · 2 hours ago") and the width of the column.

import { type RefObject, useEffect, useLayoutEffect, useMemo, useState } from "react";
import type { ProfileRow } from "../api/types";
import { type BackupInfo, backupInfo, backupInfoText, countText, formatAge, groupText } from "../common/format";

const MINUTE = 60_000;
/** Room around the text: 7 px padding on the right, 8 px on the left. */
const TEXT_MARGIN = 15;
const HEADER_MARGIN = 16;

const thisMinute = () => Math.floor(Date.now() / MINUTE) * MINUTE;

/** The time, to the minute. The window can stay open for days: when it comes
 *  back from the tray, or the computer from sleep, it is right at once. */
function useMinute(): number {
  const [minute, setMinute] = useState(thisMinute);
  useEffect(() => {
    // The same minute again draws nothing.
    const refresh = () => setMinute(thisMinute());
    const timer = setInterval(refresh, MINUTE / 4);
    document.addEventListener("visibilitychange", refresh);
    window.addEventListener("focus", refresh);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
      window.removeEventListener("focus", refresh);
    };
  }, []);
  return minute;
}

/** One text for each row, in the same order. They change with the rows and
 *  once a minute, without asking the service. */
export function useBackupInfo(rows: ProfileRow[]): BackupInfo[] {
  const now = useMinute();
  return useMemo(() => rows.map((row) => backupInfo(row, now)), [rows, now]);
}

/** Every age a backup can have: the column has room for the longest one. */
export function everyAge(): string[] {
  // Noon: a day before is always yesterday.
  const now = new Date(2026, 11, 28, 12, 0, 0);
  const ago = (days: number, hours: number, minutes: number) => {
    const at = new Date(2026, 11, 28 - days, 12 - hours, -minutes);
    const two = (value: number) => String(value).padStart(2, "0");
    const iso = `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}T${two(at.getHours())}:${two(at.getMinutes())}:00`;
    return formatAge(iso, now.getTime());
  };
  return [
    ...Array.from({ length: 60 }, (_, minutes) => ago(0, 0, minutes)),
    ...Array.from({ length: 23 }, (_, hours) => ago(0, hours + 1, 0)),
    ...Array.from({ length: 31 }, (_, days) => ago(days + 1, 0, 0)),
  ];
}

/** Width of the widest of these texts, with the font of `element`. */
function widest(texts: Iterable<string>, element: Element | null): number {
  const canvas = document.createElement("canvas").getContext("2d");
  if (!canvas || !element) return 0;
  const { fontWeight, fontSize, fontFamily } = getComputedStyle(element);
  canvas.font = `${fontWeight} ${fontSize} ${fontFamily}`;
  let width = 0;
  for (const text of texts) width = Math.max(width, canvas.measureText(text).width);
  return width;
}

/**
 * The column is as wide as its longest text can become, not as the texts of
 * now: it does not move while the ages change, while the backups are being
 * counted or while the search hides rows. The name gets all the rest.
 */
export function useInfoWidth(table: RefObject<HTMLElement | null>, infos: BackupInfo[]) {
  const ages = useMemo(() => everyAge(), []);
  // The clock does not change these: the column is measured only when they do.
  const distinct = (texts: string[]) => [...new Set(texts)].sort().join("\n");
  const beforeAge = distinct(infos.filter((info) => info.exact).map((info) => info.count));
  const withoutAge = distinct(infos.filter((info) => !info.exact).map(backupInfoText));
  useLayoutEffect(() => {
    const element = table.current;
    if (!element) return;
    const cell = element.querySelector(".profile-row .col-info");
    // No rows: keep the width the column has.
    if (!cell) return;
    const header = element.querySelector(".profile-header .col-info");
    const counts = [countText(99), groupText(9), ...beforeAge.split("\n")].map((count) => `${count} · `);
    const text = Math.max(widest(counts, cell) + widest(ages, cell), widest(withoutAge.split("\n"), cell)) + TEXT_MARGIN;
    const title = widest([header?.textContent ?? ""], header) + HEADER_MARGIN;
    element.style.setProperty("--info-width", `${Math.ceil(Math.max(text, title))}px`);
  }, [table, ages, beforeAge, withoutAge]);
}
