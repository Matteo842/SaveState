import { describe, expect, it } from "vitest";
import type { ProfileOutcome } from "../api/types";
import { cloudError, linkError, pasteError } from "../cloud_utils/cloudMessages";
import { dropMessage } from "../gui_components/ProfileCreationManager";
import { errorBox, errorHtml, errorLine, errorShort, leftOutBox, noteText, outcomesBox, unknownProblem } from "./errors";
import { plainText, sizeText } from "./format";
import { cloudProblem } from "./notices";
import { updateProblem } from "./updates";

const SOURCES = import.meta.glob<string>(
  [
    "../../../src/*.rs",
    "../../../../../crates/ss-service/src/*.rs",
    "../../../../../crates/ss-cloud/src/**/*.rs",
    "../../../../../crates/ss-updater/src/error.rs",
  ],
  { query: "?raw", import: "default", eager: true },
);
/** A Rust source without its tests; `path` from the folder `rust/`. */
const rust = (path: string) => {
  const name = path.replace("apps/savestate-gui/", "../../../").replace("crates/", "../../../../../crates/");
  const source = SOURCES[name];
  if (source === undefined) throw new Error(`no source ${name}`);
  return source.split("#[cfg(test)]")[0]!;
};
const find = (text: string, pattern: RegExp) => [...new Set([...text.matchAll(pattern)].map((match) => match[1]!))];
/** The codes of a `match`: `Self::Busy => "busy"`. */
const arms = (path: string) => find(rust(path), /=>\s*\{?\s*"([a-z]\w*)"/g);

/** The codes the Rust sources send, with where they come from. */
const SERVICE = arms("crates/ss-service/src/error.rs");
const PROGRAM = [
  ...["cloud", "commands", "handover", "updates", "controller", "place", "main"].flatMap((name) =>
    find(rust(`apps/savestate-gui/src/${name}.rs`), /failure\(\s*"(\w+)"/g),
  ),
  ...find(rust("apps/savestate-gui/src/place.rs"), /\(\s*"(no\w+)",/g),
];
const CLOUD = arms("crates/ss-cloud/src/error.rs");
const LINK = arms("crates/ss-cloud/src/link.rs");
const PASTE = arms("crates/ss-cloud/src/google/login.rs").filter((code) => code.startsWith("paste"));
const UPDATE = arms("crates/ss-updater/src/error.rs").filter((code) => code.startsWith("update"));
const DROP = [
  ...find(rust("crates/ss-service/src/drop.rs"), /message\(\s*"(\w+)"/g),
  ...find(rust("crates/ss-service/src/emulators.rs"), /code: "(\w+)"/g),
];
const NOTES = arms("crates/ss-service/src/views.rs");

/** Faults of the program itself: there is nothing better to say. */
const NO_WORDS = new Set(["internal", "invalidValue"]);

function outcome(change: Partial<ProfileOutcome>): ProfileOutcome {
  return {
    profile: "Alpha",
    status: "failed",
    code: null,
    message: "english words",
    details: [],
    sizes: [],
    notes: [],
    archive: null,
    kept: null,
    maxBackups: null,
    files: null,
    bytes: null,
    ...change,
  };
}

describe("every code of the Rust sources has its own words", () => {
  const unknown = plainText(unknownProblem());
  const without = (codes: string[], words: (code: string) => string | null | undefined) =>
    codes.filter((code) => !NO_WORDS.has(code)).filter((code) => {
      const text = words(code);
      return !text || plainText(text) === unknown;
    });

  it("reads the codes", () => {
    expect(SERVICE).toEqual(expect.arrayContaining(["tooBig", "notEnoughSpace", "savesInUse", "configNoCopy", "cardFull"]));
    expect(PROGRAM).toEqual(expect.arrayContaining(["openPage", "restart", "noSandbox"]));
    expect(CLOUD).toContain("cloudAuth");
    expect(LINK).toContain("linkGroup");
    expect(PASTE).toHaveLength(4);
    expect(UPDATE).toContain("updateIo");
    expect(DROP).toEqual(expect.arrayContaining(["ownShortcut", "emulatorNoGames", "libraryEmpty"]));
    expect(NOTES).toContain("fileLeftOut");
  });

  it("the service and the program", () => {
    expect(without([...SERVICE, ...PROGRAM.filter((code) => !code.startsWith("paste"))], (code) => errorHtml({ code }))).toEqual([]);
  });

  it("the cloud, in a window and in one line", () => {
    const error = (code: string) => ({ code, message: "english words", details: [] });
    expect(without(CLOUD, (code) => cloudError("webdav", error(code)))).toEqual([]);
    expect(without(CLOUD, (code) => cloudProblem("webdav", code))).toEqual([]);
    expect(without(LINK, (code) => linkError(error(code)))).toEqual([]);
    expect(without(PASTE, (code) => pasteError(error(code)))).toEqual([]);
  });

  it("the updates, the drops and what a job left undone", () => {
    expect(without(UPDATE, updateProblem)).toEqual([]);
    expect(without(DROP, (code) => dropMessage(code, ["x"])?.text)).toEqual([]);
    for (const code of NOTES) expect(noteText({ code, path: "C:\\x" } as Parameters<typeof noteText>[0])).toBeTruthy();
  });

  it("says the problem in bold, and never everything in bold", () => {
    for (const code of [...SERVICE, ...DROP]) {
      if (NO_WORDS.has(code)) continue;
      const html = dropMessage(code, ["x"])?.text ?? errorHtml({ code });
      const bold = /<b>(.*?)<\/b>/.exec(html)?.[1] ?? "";
      expect(bold.split(" ").length, code).toBeGreaterThan(2);
    }
  });
});

describe("the words of an error", () => {
  it("writes sizes in MB and GB, never in bytes", () => {
    const tooBig = { code: "tooBig", sizes: [1_610_612_736, 524_288_000] };
    expect(errorLine(tooBig)).toBe("The saves take 1.5 GB, but the limit is 500 MB. You can raise the limit in the settings.");
    const noSpace = { code: "notEnoughSpace", sizes: [2_147_483_648, 104_857_600] };
    expect(errorLine(noSpace)).toContain("2 GB needed, 100 MB free");
    // An automatic backup sends no sizes.
    expect(errorLine({ code: "tooBig" })).toContain("larger than the size limit");
  });

  it("keeps only the bold words for the status line", () => {
    expect(errorShort({ code: "tooBig", sizes: [1_610_612_736, 524_288_000] })).toBe("The saves take 1.5 GB, but the limit is 500 MB");
    expect(errorShort({ code: "notEnoughSpace", sizes: [2_147_483_648, 104_857_600] })).toBe(
      "There is not enough free space - 2 GB needed, 100 MB free",
    );
  });

  it("writes a size as a person would", () => {
    expect(sizeText(524_288_000)).toBe("500 MB");
    expect(sizeText(1_288_490_189)).toBe("1.2 GB");
    expect(sizeText(512)).toBe("0.5 KB");
    expect(sizeText(1)).toBe("0.1 KB");
    expect(sizeText(0)).toBe("0 KB");
  });

  it("never shows the message of the engine", () => {
    expect(errorHtml({ code: "somethingNew" })).toBe(unknownProblem());
    expect(outcomesBox([outcome({ code: "somethingNew" })])).not.toContain("english");
  });

  it("lists the paths under it, a few and then how many more", () => {
    const paths = Array.from({ length: 11 }, (_, index) => `C:\\<${index}>`);
    const text = errorBox({ code: "pathsMissing", details: paths });
    expect(text).toContain("• C:\\&lt;0&gt;");
    expect(text).not.toContain("&lt;8&gt;");
    expect(text).toContain("... and 3 more");
    // The name is already in the sentence.
    expect(errorBox({ code: "profileExists", details: ["Alpha"] }).match(/Alpha/g)).toHaveLength(1);
  });

  it("tells which files a finished backup does not hold", () => {
    expect(leftOutBox([outcome({ status: "done" })])).toBeNull();
    const notes = [{ code: "fileLeftOut" as const, path: "C:\\Saves\\a.sav" }];
    expect(leftOutBox([outcome({ status: "done", notes })])).toContain("C:\\Saves\\a.sav");
  });

  it("names the shortcuts of SaveState that were dropped", () => {
    expect(dropMessage("ownShortcut", ["Alpha.lnk"])?.text).toContain("'Alpha.lnk'");
    expect(dropMessage("ownShortcut", ["Alpha.lnk", "Beta.lnk"])?.text).toContain("• Beta.lnk");
  });
});
