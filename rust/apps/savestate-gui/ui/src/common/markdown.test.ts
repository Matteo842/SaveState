import { describe, expect, it } from "vitest";
import { type Block, type Inline, isWebPage, parseInline, parseNotes } from "./markdown";

function words(parts: Inline[]): string {
  return parts.map((part) => ("text" in part ? part.text : words(part.children))).join("");
}

function links(parts: Inline[]): string[] {
  return parts.flatMap((part) => (part.type === "link" ? [part.url] : "children" in part ? links(part.children) : []));
}

function allText(blocks: Block[]): string {
  return blocks.map((block) => (block.type === "code" ? block.text : "children" in block ? words(block.children) : "")).join("\n");
}

describe("release notes", () => {
  it("reads headings, lists, bold, code and links", () => {
    const blocks = parseNotes(
      "## What's new\r\n\r\n- **Fast** backups with `zip`\r\n  - nested\r\n1. first\r\n\r\nSee [the page](https://github.com/a/b).\r\n---\r\n```\r\n<b>raw</b>\r\n```",
    );
    expect(blocks.map((block) => block.type)).toEqual(["heading", "item", "item", "item", "paragraph", "line", "code"]);
    expect(blocks[1]).toEqual({
      type: "item",
      depth: 0,
      mark: "•",
      children: [
        { type: "bold", children: [{ type: "text", text: "Fast" }] },
        { type: "text", text: " backups with " },
        { type: "code", text: "zip" },
      ],
    });
    expect(blocks[2]).toMatchObject({ depth: 1 });
    expect(blocks[3]).toMatchObject({ mark: "1." });
    expect(blocks[4]).toMatchObject({ children: [{ text: "See " }, { type: "link", url: "https://github.com/a/b" }, { text: "." }] });
    // In a code block a tag is only text, as every other text here.
    expect(blocks[6]).toEqual({ type: "code", text: "<b>raw</b>" });
  });

  it("leaves HTML out and keeps its words", () => {
    const text = allText(
      parseNotes(
        '<details><summary>More</summary>\n<img src="https://evil.example/x.png" onerror="alert(1)">hello<script>alert(1)</script>\n<!-- hidden\nlines -->end ![shot](https://evil.example/y.png)',
      ),
    );
    expect(text).toContain("More");
    expect(text).toContain("hello");
    expect(text).toContain("end shot");
    expect(text).not.toMatch(/[<>]|onerror|hidden|evil/);
  });

  it("makes only https addresses clickable", () => {
    const bad = "[a](javascript:alert(1)) [b](http://x.example) [c](file:///C:/Windows/System32/calc.exe) [d](ms-settings:) http://y.example";
    expect(links(parseInline(bad))).toEqual([]);
    expect(words(parseInline(bad))).toContain("http://y.example");
    expect(links(parseInline("go to https://github.com/a/b/issues/3, or (https://example.org)."))).toEqual([
      "https://github.com/a/b/issues/3",
      "https://example.org",
    ]);
    // The name in front of the address does not hide where it goes.
    expect(isWebPage("https://github.com@evil.example/")).toBe(false);
    expect(isWebPage("https://user:pass@github.com/")).toBe(false);
    expect(isWebPage("https://github.com/a b")).toBe(false);
  });

  it("survives long and strange texts quickly", () => {
    const started = performance.now();
    for (const piece of ["*", "_", "[", "[a](", "`", "<", "**a", "> ", "- ", "![", "<!--", "https://"]) {
      parseNotes(piece.repeat(60_000));
      parseNotes(`${piece}\n`.repeat(20_000));
    }
    expect(performance.now() - started).toBeLessThan(2000);
  });

  it("does not take file names for italics", () => {
    expect(parseInline("game_save_profiles.json and 2 * 3 * 4")).toEqual([
      { type: "text", text: "game_save_profiles.json and 2 * 3 * 4" },
    ]);
  });
});
