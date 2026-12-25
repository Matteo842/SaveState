// log.ts — what the user sees and answers, in the log of the program: the
// windows that open and close, each message box with its answer. The lines
// go through ss-log, which removes the secrets.

import type { LogLevel } from "../api/types";
import { withoutTags } from "./format";

type Write = (level: LogLevel, text: string) => void;

let write: Write = () => {};

/** Called once at the start; before it (and in the tests) nothing is written. */
export function setLogWriter(writer: Write): void {
  write = writer;
}

export function logLine(level: LogLevel, text: string): void {
  write(level, text);
}

/** A text of a message box as one line: no tags, no line breaks. */
export function oneLine(text: string): string {
  return withoutTags(text.replace(/<br\s*\/?>/gi, " "))
    .replace(/\s+/g, " ")
    .trim();
}
