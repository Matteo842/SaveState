// markdown.ts — release notes as data. They come from outside (GitHub), so
// they never become HTML: this reads the small part of Markdown the notes
// use into plain objects, and the page draws each one with an element of
// its own (dialogs/ReleaseNotes.tsx). HTML tags are left out, pictures are
// not loaded, and only `https` links can be clicked.

import { withoutTags } from "./format";

export type Inline =
  | { type: "text"; text: string }
  | { type: "code"; text: string }
  | { type: "bold" | "italic"; children: Inline[] }
  | { type: "link"; url: string; children: Inline[] };

export type Block =
  | { type: "heading"; level: number; children: Inline[] }
  | { type: "paragraph" | "quote"; children: Inline[] }
  /** `depth` 0 = first level; `mark` = "•" or "1.". */
  | { type: "item"; depth: number; mark: string; children: Inline[] }
  | { type: "code"; text: string }
  | { type: "line" };

/** Longer notes are cut: nobody reads them here, and GitHub has them all. */
const MAX_LENGTH = 40_000;
/** A longer line or paragraph is split: the search inside it stays quick. */
const MAX_LINE = 2000;
const MAX_NESTING = 4;

/** An address a click may open: the same rule as src/updates.rs. */
export function isWebPage(url: string): boolean {
  return /^https:\/\/[a-z0-9.:-]+(?:[/?#][^\s"'`<>\\^{}|]*)?$/i.test(url);
}

/** Comments, tags (their text stays) and the usual entities. */
function withoutHtml(line: string): string {
  return withoutTags(line)
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&nbsp;/g, " ")
    .replace(/&amp;/g, "&");
}

const TOKEN = new RegExp(
  [
    "(`+)(.+?)\\1", // 1-2 code
    "!\\[([^\\]]*)\\]\\([^)\\s]*[^)]*\\)", // 3 picture
    "\\[([^\\]]+)\\]\\(([^)\\s]+)[^)]*\\)", // 4-5 link
    "\\*\\*([^*]+)\\*\\*|__([^_]+)__", // 6-7 bold
    "\\*([^*\\s][^*]*)\\*|(?<![\\w])_([^_\\s][^_]*)_(?!\\w)", // 8-9 italic
    "(https://[^\\s<>\"'`\\\\^{}|)\\]]+)", // 10 plain address
  ].join("|"),
  "g",
);

export function parseInline(text: string, nesting = 0): Inline[] {
  if (nesting >= MAX_NESTING) return [{ type: "text", text }];
  const found: Inline[] = [];
  const add = (plain: string) => {
    if (plain) found.push({ type: "text", text: plain });
  };
  let last = 0;
  for (const match of text.matchAll(TOKEN)) {
    add(text.slice(last, match.index));
    last = match.index + match[0].length;
    const [, , code, picture, label, target, bold, bold2, italic, italic2, address] = match;
    if (code !== undefined) {
      found.push({ type: "code", text: code.trim() || code });
    } else if (picture !== undefined) {
      add(picture);
    } else if (label !== undefined) {
      const children = parseInline(label, nesting + 1);
      // Another kind of address (http, file, javascript) stays a text.
      if (isWebPage(target)) found.push({ type: "link", url: target, children });
      else found.push(...children);
    } else if (address !== undefined) {
      // "see https://a.b/c." — the full stop is not of the address.
      const url = address.replace(/[.,;:!?*_]+$/, "");
      if (isWebPage(url)) found.push({ type: "link", url, children: [{ type: "text", text: url }] });
      else add(url);
      add(address.slice(url.length));
    } else {
      const strong = bold ?? bold2;
      const children = parseInline(strong ?? italic ?? italic2 ?? "", nesting + 1);
      found.push({ type: strong === undefined ? "italic" : "bold", children });
    }
  }
  add(text.slice(last));
  return found;
}

export function parseNotes(notes: string): Block[] {
  const blocks: Block[] = [];
  let paragraph: string[] = [];
  let length = 0;
  const endParagraph = () => {
    if (paragraph.length) blocks.push({ type: "paragraph", children: parseInline(paragraph.join(" ")) });
    paragraph = [];
    length = 0;
  };
  let code: string[] | null = null;
  const plain = notes.slice(0, MAX_LENGTH).replace(/<!--[\s\S]*?(?:-->|$)/g, "");
  for (const raw of plain.split(/\r\n|\r|\n/)) {
    if (/^\s*```/.test(raw)) {
      endParagraph();
      if (code) blocks.push({ type: "code", text: code.join("\n") });
      code = code ? null : [];
      continue;
    }
    if (code) {
      code.push(raw);
      continue;
    }
    const line = withoutHtml(raw.slice(0, MAX_LINE)).trimEnd();
    if (!line.trim()) {
      endParagraph();
      continue;
    }
    const heading = /^ {0,3}(#{1,6})\s+(.*?)\s*#*$/.exec(line);
    const item = /^(\s*)(?:([-*+])|(\d{1,4})[.)])\s+(.*)$/.exec(line);
    const quote = /^\s*>\s?(.*)$/.exec(line);
    if (/^\s*(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})$/.test(line)) {
      endParagraph();
      blocks.push({ type: "line" });
    } else if (heading) {
      endParagraph();
      blocks.push({ type: "heading", level: heading[1].length, children: parseInline(heading[2]) });
    } else if (item) {
      endParagraph();
      const [, indent, , number, rest] = item;
      const depth = Math.min(3, Math.floor(indent.replace(/\t/g, "    ").length / 2));
      const text = rest.replace(/^\[ \]\s/, "☐ ").replace(/^\[x\]\s/i, "☑ ");
      blocks.push({ type: "item", depth, mark: number ? `${number}.` : "•", children: parseInline(text) });
    } else if (quote) {
      endParagraph();
      blocks.push({ type: "quote", children: parseInline(quote[1]) });
    } else {
      paragraph.push(line.trim());
      length += line.length;
      if (length > MAX_LINE) endParagraph();
    }
  }
  // A code block that never ends is still shown.
  if (code) blocks.push({ type: "code", text: code.join("\n") });
  endParagraph();
  return blocks;
}
