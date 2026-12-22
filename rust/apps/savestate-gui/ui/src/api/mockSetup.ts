// mockSetup.ts — the start, the updates, portable mode and the log of the
// browser preview. The states are chosen in the address:
//   ?start=first|first-found   the first launch (found: the default backup
//                      folder already holds a configuration; so does any
//                      folder with "old" in its name)
//   ?start=portable|pointer|pointer-new|broken|locked|folder|folder-other
//                      the other questions before the Home
//   ?start=notes       a small problem, told once (clear localStorage)
//   ?update=available|downloaded|failed|flatpak|nokey|uptodate|skipped|installing
//   ?update=busy       "Install and restart" while a backup runs
//   ?log               the log panel gets lines of every level

import type { Service } from "./service";
import type { ConfigProblem, LogLevel, LogLine, SettingsEdit, StartupQuestion, UpdateState, UpdateView } from "./types";

const NOTES = `## What's new in v4.1

- **Faster backups**: the zip is written once, see [the notes](https://github.com/Matteo842/SaveState/releases)
- New emulators:
  - melonDS
  - \`Azahar\`
- Fixed a crash with *very* long names

1. Close the games
2. Update

> Your backups stay as they are.

<img src="https://example.org/x.png" onerror="alert(1)"> [not a page](javascript:alert(1))

\`\`\`
SaveState.exe --minimized
\`\`\`
`;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function problem(change: Partial<ConfigProblem>): ConfigProblem {
  const file = "C:\\Users\\Player\\AppData\\Local\\SaveState\\game_save_profiles.json";
  return { file, code: "broken", copy: `${file}.corrupt-20261222_101500`, detail: "expected value", items: [], serious: true, ...change };
}

function firstQuestion(start: string | null): StartupQuestion | null {
  switch (start) {
    case "first":
    case "first-found":
      return { kind: "firstLaunch" };
    case "portable":
      return { kind: "settingsMissing", file: "E:\\Backups\\.savestate\\settings.json" };
    case "pointer":
    case "pointer-new":
      return { kind: "portableFound", folder: "D:\\SaveState Backups\\.savestate", perUser: start === "pointer" };
    case "broken":
      return { kind: "problems", canRestore: true, problems: [problem({})] };
    case "locked":
      return {
        kind: "problems",
        canRestore: false,
        problems: [problem({ code: "unreadable", copy: null }), problem({ code: "tooNew", copy: null, file: "C:\\Cfg\\settings.json" })],
      };
    case "folder":
    case "folder-other":
      return {
        kind: "backupFolderMissing",
        folder: "E:\\Games\\Backups",
        elsewhere: start === "folder" ? [] : ["F:\\Games\\Backups", "G:\\Games\\Backups"],
      };
    case "copy-failed":
      return {
        kind: "safetyCopyFailed",
        folder: "C:\\Users\\Player\\AppData\\Local\\SaveState",
        detail: "the safety copy of the 3.x files could not be made: There is not enough space on the disk. (os error 112)",
      };
    case "old":
    case "old-running":
      return {
        kind: "from3x",
        copy: "C:\\Users\\Player\\AppData\\Local\\SaveState\\backup-v3\\20261222_101500",
        running: start === "old-running",
      };
    case "old-open":
      return { kind: "from3x", copy: null, running: true };
    default:
      return null;
  }
}

type Setup = Pick<
  Service,
  | "startup"
  | "answerStartup"
  | "hasConfiguration"
  | "startupDone"
  | "quit"
  | "restart"
  | "switchPortable"
  | "updateState"
  | "onUpdateState"
  | "checkForUpdate"
  | "downloadUpdate"
  | "cancelUpdate"
  | "installUpdate"
  | "isBusy"
  | "skipUpdate"
  | "openWebPage"
  | "logLines"
  | "logMessage"
  | "openLogFolder"
  | "startPhase"
  | "setDeveloperMode"
>;

export function mockSetup(
  choice: URLSearchParams,
  save: { settings: (edit: SettingsEdit) => Promise<unknown>; language: (code: string) => void; portable: (on: boolean) => void },
): Setup {
  // ---- The log -----------------------------------------------------------
  const lines: LogLine[] = [];
  let detailed = false;
  const log = (level: LogLevel, text: string) => {
    if (level === "debug" && !detailed) return;
    const now = new Date();
    const time = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")} ${now.toTimeString().slice(0, 8)},${String(now.getMilliseconds()).padStart(3, "0")}`;
    lines.push({ number: (lines.at(-1)?.number ?? 0) + 1, time, level, text });
    if (lines.length > 2000) lines.shift();
  };
  log("info", "SaveState 4.0.0-alpha.0 in the browser: fake profiles, nothing is saved");
  if (choice.has("log")) {
    setInterval(() => log("info", "'Pixel Knights': no change since the last backup"), 1500);
    setInterval(() => log("warning", "Backup of 'Quiet Meadow' skipped [pathsMissing]: the save folder was not found"), 4000);
    setInterval(() => log("error", "[cloudAuth] FTP server ftp://player:***@nas.local refused the password"), 7000);
    setInterval(() => log("debug", "Automatic backup of 'Neon Drift' (Interval)"), 2500);
  }

  // ---- The start -----------------------------------------------------------
  const start = choice.get("start");
  let question = firstQuestion(start);
  const notes = start === "notes" ? [problem({ code: "valuesIgnored", serious: false, items: ["max_backups"], copy: null })] : [];

  // ---- Updates ---------------------------------------------------------------
  const wanted = choice.get("update");
  const release: UpdateView = {
    current: "4.0.0",
    latest: "v4.1",
    newer: true,
    skipped: wanted === "skipped",
    releaseName: "SaveState 4.1",
    releaseUrl: "https://github.com/Matteo842/SaveState/releases/tag/v4.1",
    notes: NOTES,
    publishedAt: "2026-12-20T10:00:00Z",
    install:
      wanted === "flatpak"
        ? {
            canInstall: false,
            program: "/app/bin/savestate",
            problemCode: "updateManaged",
            problem: "installed with Flatpak",
            managerCommand: "flatpak update io.github.Matteo842.SaveState",
          }
        : wanted === "nokey"
          ? { canInstall: false, program: null, problemCode: "updateNoKey", problem: "no key", managerCommand: null }
          : { canInstall: true, program: "C:\\SaveState\\SaveState.exe", problemCode: null, problem: null, managerCommand: null },
  };
  const listeners = new Set<(state: UpdateState) => void>();
  let update: UpdateState = { state: "idle", release: null };
  /** `?update=busy`: the backup in the way ends after some seconds. */
  let busyUntil = 0;
  const set = (state: UpdateState) => {
    update = state;
    listeners.forEach((listener) => listener(state));
  };
  let cancelled = false;
  const first = (): UpdateState | null => {
    switch (wanted) {
      case null:
        return null;
      case "failed":
        return {
          state: "failed",
          release,
          error: { code: "updateDidNotStart", message: "the new version did not start (it ended with code 1)", details: [] },
        };
      case "uptodate":
        return { state: "upToDate", release: { ...release, latest: "4.0.0", newer: false } };
      case "downloaded":
      case "busy":
        return { state: "downloaded", release };
      case "installing":
        return { state: "installing", release };
      default:
        return { state: "available", release };
    }
  };

  return {
    startup: async (problemsSeen) => ({
      question: question?.kind === "problems" && problemsSeen ? null : question,
      notes,
      restartNeeded: false,
    }),
    answerStartup: async (answer) => {
      await sleep(200);
      if (answer.kind === "retry") return;
      if (answer.kind === "setUpAgain" || (answer.kind === "refusePortable" && start === "pointer-new")) {
        question = { kind: "firstLaunch" };
        return;
      }
      if (answer.kind === "save") {
        if (!answer.setup.restore) await save.settings(answer.setup.settings);
        if (answer.setup.language) save.language(answer.setup.language);
        save.portable(answer.setup.portable);
      }
      question = null;
    },
    hasConfiguration: async (folder) => folder.includes("old") || (start === "first-found" && folder === "C:\\Mock\\Backups"),
    startupDone: async () => {
      const state = first();
      if (state) setTimeout(() => set(state), 800);
    },
    quit: async () => log("info", "SaveState ends"),
    restart: async () => log("info", "SaveState starts again"),
    switchPortable: async (on) => {
      await sleep(300);
      save.portable(on);
    },
    updateState: async () => update,
    onUpdateState: async (listener) => {
      // The page listens twice with the same function (StrictMode).
      const own = (state: UpdateState) => listener(state);
      listeners.add(own);
      return () => listeners.delete(own);
    },
    checkForUpdate: async () => {
      set({ state: "checking", release: update.release });
      await sleep(900);
      set({ state: "available", release: { ...release, skipped: update.release?.skipped ?? false } });
    },
    downloadUpdate: async () => {
      cancelled = false;
      const total = 21_430_000;
      for (let done = 0; done <= total; done += total / 40) {
        if (cancelled) return set({ state: "available", release: update.release });
        set({ state: "downloading", done: Math.round(done), total, release: update.release });
        await sleep(120);
      }
      set({ state: "downloaded", release: update.release });
    },
    cancelUpdate: async () => {
      cancelled = true;
    },
    isBusy: async () => performance.now() < busyUntil,
    installUpdate: async () => {
      if (wanted === "busy" && busyUntil === 0) busyUntil = performance.now() + 6000;
      if (performance.now() < busyUntil) throw { code: "busy", message: "another operation is running", details: [] };
      set({ state: "installing", release: update.release });
      await sleep(2500);
      set({
        state: "failed",
        release: update.release,
        error: { code: "updateDidNotStart", message: "the browser preview cannot start a program", details: [] },
      });
    },
    skipUpdate: async (skip) => {
      if (update.release) set({ ...update, release: { ...update.release, skipped: skip } });
    },
    openWebPage: async (url) => log("info", `opens ${url}`),
    logLines: async (after) => ({ lines: lines.filter((line) => line.number > after), detailed }),
    logMessage: async (level, text) => log(level, text),
    openLogFolder: async () => log("info", "opens the folder of the log"),
    startPhase: async (what) => log("info", `Start: ${what}`),
    setDeveloperMode: async (on) => {
      detailed = on;
      log("info", `Developer Mode ${on ? "ENABLED" : "DISABLED"}`);
    },
  };
}
