import { describe, expect, it } from "vitest";
import { detectSystemLanguage, format, matchLanguage, resolveLanguage, tr } from "./i18n";

describe("i18n", () => {
  it("fills {0} {1} like Python str.format", () => {
    expect(format("Group ({0}) | Last: {1}", [2, "12/12/2026 09:20"])).toBe(
      "Group (2) | Last: 12/12/2026 09:20",
    );
    expect(format("{1} {0} {2}", ["a", "b"])).toBe("b a {2}");
  });

  it("returns the English text before a language is loaded", () => {
    expect(tr("Restore")).toBe("Restore");
    expect(tr("Backup completed: {0} profile(s) backed up.", 3)).toBe(
      "Backup completed: 3 profile(s) backed up.",
    );
  });

  it("matches system locales like common/i18n.py", () => {
    expect(matchLanguage("it-IT")).toBe("it");
    expect(matchLanguage("pt_BR")).toBe("pt");
    expect(matchLanguage("zh-Hans-CN")).toBe("zh_CN");
    expect(matchLanguage("zh-TW")).toBeNull();
    expect(matchLanguage("nl-NL")).toBeNull();
    expect(detectSystemLanguage(["nl-NL", "de-DE"])).toBe("de");
    expect(detectSystemLanguage(["zh-TW", "fr-FR"])).toBe("fr");
    expect(detectSystemLanguage([])).toBe("en");
    expect(resolveLanguage("ru", ["it-IT"])).toBe("ru");
    expect(resolveLanguage("auto", ["it-IT"])).toBe("it");
    expect(resolveLanguage("xx", ["es-ES"])).toBe("es");
  });
});
