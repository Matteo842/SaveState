import { describe, expect, it } from "vitest";
import type { ConfigProblem } from "../api/types";
import { notesKey, problemText, shortList } from "./startup";

function problem(change: Partial<ConfigProblem>): ConfigProblem {
  return { file: "C:\\Cfg\\settings.json", code: "broken", copy: null, detail: "", items: [], serious: true, ...change };
}

describe("problems of the configuration", () => {
  it("says which file and where its copy is", () => {
    const text = problemText(problem({ copy: "C:\\Cfg\\settings.json.corrupt-1" }));
    expect(text).toContain("'settings.json'");
    expect(text).toContain("C:\\Cfg\\settings.json.corrupt-1");
  });

  it("says that a file it cannot read is never written over", () => {
    for (const code of ["brokenNotCopied", "unreadable", "tooNew"] as const) {
      expect(problemText(problem({ code }))).toContain("will not write over it");
    }
  });

  it("keeps a long list short", () => {
    expect(shortList(["a", "b"])).toBe("a, b");
    expect(shortList(Array.from({ length: 12 }, (_, i) => `p${i}`))).toMatch(/p7, \+4$/);
  });

  it("tells a small problem again only when it changes", () => {
    const one = notesKey([problem({ code: "valuesIgnored", items: ["max_backups"] })]);
    expect(notesKey([problem({ code: "valuesIgnored", items: ["max_backups"], detail: "other" })])).toBe(one);
    expect(notesKey([problem({ code: "valuesIgnored", items: ["max_backups", "theme"] })])).not.toBe(one);
  });
});
