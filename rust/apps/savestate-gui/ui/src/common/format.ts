// format.ts — dates, sizes and the "Backup Info" text, as 3.x shows them.

import { currentLanguage, tr, trn } from "./i18n";
import type { ProfileRow } from "../api/types";

/** Text of the user (a profile name) inside a message with <b> and <br>. */
export function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** The opposite, for one line of plain text: our own <b> and <br> go away. */
export function plainText(html: string): string {
  return html
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<\/?b>/gi, "")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&amp;/g, "&");
}

/** The name of a field without the ":" the 3.x forms had after it. */
export function fieldName(text: string): string {
  return text.replace(/\s*[:：]$/, "");
}

/** The two parts of a long path: only the first one is shortened, because
 *  the last folders tell which game it is. */
export function pathParts(path: string): [string, string] {
  const parts = path.split(/(?<=[\\/])/);
  const tail = parts.splice(-2).join("");
  return [parts.join(""), tail];
}

/** A folder to compare, as Windows does: capital letters, the kind of slash
 *  and one at the end do not count. The folders above it are its starts at
 *  each "/". */
export function folderKey(path: string): string {
  return path.replace(/[\\/]+/g, "/").replace(/\/$/, "").toLowerCase();
}

/** "2026-12-12T09:20:00" → a local Date (no time zone: the service sends local times). */
export function parseLocal(iso: string): Date | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?/.exec(iso);
  if (!match) return null;
  const [, year, month, day, hour, minute, second] = match;
  return new Date(
    Number(year),
    Number(month) - 1,
    Number(day),
    Number(hour),
    Number(minute),
    Number(second ?? "0"),
  );
}

/** Making one costs much more than using it, and the Home can have 1000 rows. */
const formatters = new Map<string, { day: Intl.DateTimeFormat; time: Intl.DateTimeFormat }>();
const relative = new Map<string, Intl.RelativeTimeFormat>();

function dateFormatters(locale: string | undefined) {
  let made = formatters.get(locale ?? "");
  if (!made) {
    made = {
      day: new Intl.DateTimeFormat(locale, { day: "2-digit", month: "2-digit", year: "numeric" }),
      time: new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }),
    };
    formatters.set(locale ?? "", made);
  }
  return made;
}

/**
 * Short date and time in the user's format, like QLocale.toString(dt,
 * ShortFormat) in 3.x with the Windows regional settings ("12/12/2026 09:20"
 * in Italy). `locale` is only given by the tests.
 */
export function formatDateTime(iso: string, locale?: string): string {
  const date = parseLocal(iso);
  if (!date) return "???";
  const { day, time } = dateFormatters(locale);
  return `${day.format(date)} ${time.format(date)}`;
}

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
/** `now` is up to a minute old (useBackupInfo.ts): a backup made in the
 *  meantime is not one of the future. */
const NOW_CAN_BE_LATE = 2 * MINUTE;
/** From here on an age says less than the date. */
const OLDEST_AGE_DAYS = 30;

/** The days between two dates of the calendar, whatever the hour is. */
function calendarDays(from: Date, to: Date): number {
  const day = (date: Date) => Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  return (day(to) - day(from)) / (24 * HOUR);
}

/**
 * How old a backup is, in the language of the program: "just now", "5
 * minutes ago", "2 hours ago", "yesterday", "3 days ago", then the date. Also
 * a time in the future (the clock was changed) is a date.
 */
export function formatAge(iso: string, now: number, locale?: string): string {
  const date = parseLocal(iso);
  if (!date) return "???";
  const passed = now - date.getTime();
  const days = calendarDays(date, new Date(now));
  if (passed < -NOW_CAN_BE_LATE || days > OLDEST_AGE_DAYS) return dateFormatters(locale).day.format(date);
  if (passed < MINUTE) return tr("just now");
  const language = currentLanguage().replace("_", "-");
  let words = relative.get(language);
  if (!words) {
    words = new Intl.RelativeTimeFormat(language, { numeric: "auto" });
    relative.set(language, words);
  }
  if (passed < HOUR) return words.format(-Math.floor(passed / MINUTE), "minute");
  if (passed < 24 * HOUR) return words.format(-Math.floor(passed / HOUR), "hour");
  // The day the clocks go back has 25 hours.
  return words.format(-Math.max(1, days), "day");
}

/** The "Backup Info" column: "5 backups" and "2 hours ago". One of the two
 *  can be empty. */
export interface BackupInfo {
  count: string;
  age: string;
  /** Date and time of the last backup, for the hint of the mouse. */
  exact?: string;
}

export const countText = (backups: number) => trn("{0} backup", "{0} backups", backups);
export const groupText = (members: number) => tr("Group ({0})", members);

export function backupInfo(row: ProfileRow, now: number, locale?: string): BackupInfo {
  // 3.x showed "No backups" when the folder could not be read; 4.0 says so.
  if (row.listError) return { count: "", age: tr("Error") };
  const none = row.backupCount === 0 || !row.lastBackup;
  if (none && !row.isGroup) return { count: tr("No backups"), age: "" };
  const count = row.isGroup ? groupText(row.members.length) : countText(row.backupCount);
  if (!row.lastBackup) return { count, age: tr("No backups") };
  return {
    count,
    age: formatAge(row.lastBackup, now, locale),
    exact: formatDateTime(row.lastBackup, locale),
  };
}

/** The whole text of the cell. */
export function backupInfoText({ count, age }: BackupInfo): string {
  return count && age ? `${count} · ${age}` : count || age;
}

/** "Backup_Hollow Lantern_20261212_092000.zip" → "Backup_Hollow Lantern" (core_logic). */
export function displayNameFromBackup(fileName: string): string {
  const stripped = fileName.replace(/_\d{8}_\d{6}\.zip$/i, "");
  if (stripped !== fileName) return stripped;
  return fileName.toLowerCase().endsWith(".zip") ? fileName.slice(0, -4) : fileName;
}

/** "Backup_X (12/12/2026 09:20)", the label of a backup in Restore and Manage Backups. */
export function backupLabel(fileName: string, time: string, locale?: string): string {
  return `${displayNameFromBackup(fileName)} (${formatDateTime(time, locale)})`;
}

/** 1536 → "1.5 KB", one decimal; never in bytes: 512 → "0.5 KB", 1 → "0.1 KB". */
export function formatSize(bytes: number): string {
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes === 0 ? 0 : Math.max(0.1, bytes / 1024);
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(1)} ${units[unit]}`;
}

/** A size in a sentence: "500 MB", "1.2 GB", "0.5 KB". */
export function sizeText(bytes: number): string {
  return formatSize(bytes).replace(".0 ", " ");
}

/** The last part of a path, for messages ("C:\a\b.zip" → "b.zip"). */
export function baseName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}
