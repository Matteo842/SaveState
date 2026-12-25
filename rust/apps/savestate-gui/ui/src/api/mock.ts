// mock.ts — a fake service for the page opened in a plain browser
// (`pnpm dev`, no Tauri). It shows the profiles of the 3.4 screenshot
// (docs/rust-rewrite/ui-3.4/home.png) so the two Homes can be compared side
// by side. Nothing here touches a file: every change lives in memory only.
//
// Automatic backup: a few seconds after "Enable automatic backup" is saved
// a pretended one runs, with its notification. The states that need another
// computer are chosen in the address:
//   ?notify            one notification of each kind; =missing: the save
//                      folders that disappeared
//   ?cloud=...         the cloud: mockCloud.ts lists its states
//   ?joined            a picked emulator game was in a profile with one card
//   ?steam=... ?minecraft=...   the games to add: mockGames.ts
//   ?pad=on|off        the controller: mockController.ts
//   ?tray=off          "Minimize to tray" starts off
//   ?auto=other|failed another SaveState holds the scheduler, or it broke
//   ?autostart=sandbox|unsupported|taskmanager|copy   the startup entry
//   ?themes=... ?pick=...   the themes of the user: mockThemes.ts
//   ?start=... ?update=... ?log   the start, the updates, the log: mockSetup.ts

import { tr } from "../common/i18n";
import { DARK, showTheme, type ThemeChoice, THEMES, userThemes } from "../common/theme";
import { mockCloud } from "./mockCloud";
import { mockController } from "./mockController";
import { mockGames, mockGamesDrop } from "./mockGames";
import { mockSetup } from "./mockSetup";
import { mockThemes } from "./mockThemes";
import { mockToasts } from "./mockToasts";
import type { Service } from "./service";
import type {
  AppInfo,
  AutoBackupEdit,
  AutostartState,
  BackgroundView,
  BackupRow,
  EmulatorGameGroup,
  EmulatorGameView,
  EmulatorPlace,
  GroupSettingsEdit,
  IconChange,
  JobReport,
  Notice,
  ProfileOutcome,
  ProfileRow,
  RestoreRequest,
  RunnerState,
  SchedulerEvent,
  ServiceEvent,
  SettingsEdit,
  SettingsView,
} from "./types";

/** The colored letter squares of the 3.4 screenshot (fake game icons). */
const MOCK_ICON_COLORS: Record<string, string> = {
  "Hollow Lantern": "#E0883A",
  "Pixel Knights": "#3DAA4F",
  "Starfall Odyssey": "#4A7BD0",
  "Clockwork Garden": "#D9A520",
  "Ember Tactics": "#D9534F",
  "Frostbite Harbor": "#2BB3C9",
  "Lunar Farm": "#8E8CD8",
  "Neon Drift": "#C054C9",
  "Quiet Meadow": "#5BAE6A",
  "Rune Forge": "#9A6B4A",
  "Tidal Echo": "#3C8DBC",
};

interface MockProfile {
  name: string;
  /** Own backup settings (3.x overrides), as the editor screenshot. */
  overrides?: { maxBackups: number; compression: string; maxSourceSizeMb: number; checkFreeSpace: boolean };
  auto?: AutoBackupEdit;
  favorite: boolean;
  note?: string;
  /** Backups, newest first, as minutes before the start of the page. */
  backups: number[];
  locked?: number;
  members?: string[];
  /** The picture picked with "Change Icon...". */
  customIcon?: string;
  groupSettings?: GroupSettingsEdit;
}

/** A square with a letter, as a picture address. */
function letterIcon(letter: string, color: string): string {
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x=".5" y=".5" width="15" height="15" rx="3" fill="${color}"/>` +
    `<text x="8" y="11.6" text-anchor="middle" font-size="9.5" font-weight="700" fill="#fff" font-family="Segoe UI, Arial, sans-serif">${letter}</text></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** In minutes. */
const HOUR = 60;
const DAY = 24 * HOUR;

const PROFILES: MockProfile[] = [
  { name: "Hollow Lantern", favorite: true, note: "Chapter 3, before the boss.", backups: [40, 95, 160, 220, 300], locked: 2 },
  { name: "Pixel Knights", favorite: true, backups: [0, 130] },
  { name: "Starfall Odyssey", favorite: true, backups: [19, 75, 200] },
  {
    name: "Clockwork Garden",
    favorite: false,
    backups: [54, 180],
    overrides: { maxBackups: 10, compression: "maximum", maxSourceSizeMb: 1024, checkFreeSpace: true },
    auto: {
      enabled: true,
      mode: "process_close",
      intervalMinutes: 60,
      processNames: ["ClockworkGarden.exe"],
      syncOnline: false,
    },
  },
  { name: "Ember Tactics", favorite: false, backups: [2 * HOUR + 5, 5 * HOUR] },
  { name: "Frostbite Harbor", favorite: false, backups: [] },
  { name: "Lunar Farm", favorite: false, backups: [DAY + 5] },
  { name: "Neon Drift", favorite: false, backups: [21 * DAY, 22 * DAY, 23 * DAY] },
  { name: "Quiet Meadow", favorite: false, backups: [] },
  { name: "Rune Forge", favorite: false, backups: [90 * DAY] },
  { name: "Tidal Echo", favorite: false, backups: [5 * DAY, 9 * DAY] },
  { name: "Weekend Pack", favorite: false, backups: [], members: ["Rune Forge", "Tidal Echo"] },
];

/** Now: the Home says how old a backup is. */
const BASE = Date.now();

function iso(time: number): string {
  const date = new Date(time);
  const two = (value: number) => String(value).padStart(2, "0");
  return (
    `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}` +
    `T${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}`
  );
}

function stamp(time: number): string {
  return iso(time).replace(/[-:]/g, "").replace("T", "_");
}

function makeBackup(name: string, time: number): BackupRow {
  const fileName = `Backup_${name}_${stamp(time)}.zip`;
  return {
    path: `C:\\Mock\\Backups\\${name}\\${fileName}`,
    fileName,
    time: iso(time),
    size: 180_000 + (time % 97) * 1_000,
    locked: false,
    note: null,
  };
}

const themeCalled = (id: string | null) => [...THEMES, ...userThemes()].find((one) => one.id === id) ?? DARK;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export function mockService(): Service {
  // For tools/cut-texts.mjs, which looks for buttons by their English text.
  Object.assign(window, { tr, showTheme: (id: string) => showTheme(themeCalled(id)) });
  const backups = new Map<string, BackupRow[]>();
  const favorites = new Map<string, boolean>();
  for (const profile of PROFILES) {
    favorites.set(profile.name, profile.favorite);
    if (profile.members) continue;
    const rows = profile.backups.map((minutes) => makeBackup(profile.name, BASE - minutes * 60_000));
    if (profile.locked !== undefined && rows[profile.locked]) rows[profile.locked].locked = true;
    if (rows[1] && profile.note) rows[1].note = "Before the update.";
    if (rows[2]?.locked) rows[2].note = "Last save before the final boss, with every lantern lit and the secret ending still open.";
    backups.set(profile.name, rows);
  }
  const listeners = new Set<(event: ServiceEvent) => void>();
  const autoListeners = new Set<(event: SchedulerEvent) => void>();
  const hiddenListeners = new Set<(why: BackgroundView) => void>();
  const choice = new URLSearchParams(window.location.search);
  // The 3.4 settings-panel.png values.
  /** Cancel on "Searching...". */
  let searchStopped = false;
  let settings: SettingsView = {
    backupBaseDir: "C:\\Mock\\Backups",
    portable: false,
    portableAvailable: true,
    maxSourceSizeMb: 500,
    maxBackups: 5,
    compression: "standard",
    checkFreeSpace: true,
    checkUpdates: false,
    globalDrag: false,
    shortenPaths: true,
    minimizeToTray: choice.get("tray") !== "off",
    autoBackupProfiles: [],
    periodicSync: false,
    showProfileIcons: true,
    language: new URLSearchParams(window.location.search).get("lang") ?? "en",
  };
  const savePath = (name: string) => `C:\\Users\\Player\\AppData\\Roaming\\${name}`;
  const emit = (event: ServiceEvent) => listeners.forEach((listener) => listener(event));
  const themes: ThemeChoice = { side: "dark", dark: "dark", light: "light" };
  const ownThemes = mockThemes(choice, themes);
  // ?theme=light, or the id of another theme (?theme=oled).
  const askedTheme = themeCalled(choice.get("theme"));
  Object.assign(themes, { side: askedTheme.base, [askedTheme.base]: askedTheme.id });

  const rowOf = (profile: MockProfile): ProfileRow => {
    const own = (name: string) => backups.get(name) ?? [];
    const lists = profile.members ? profile.members.map(own) : [own(profile.name)];
    const all = lists.flat().sort((a, b) => b.time.localeCompare(a.time));
    return {
      id: profile.name,
      name: profile.name,
      isGroup: Boolean(profile.members),
      favorite: favorites.get(profile.name) ?? false,
      note: profile.note ?? null,
      icon: profile.customIcon ?? (MOCK_ICON_COLORS[profile.name] ? "mock" : null),
      backupCount: all.length,
      lastBackup: all[0]?.time ?? null,
      members: (profile.members ?? []).map((name) => ({ id: name, name, unsupported: null })),
      unsupported: null,
      listError: null,
    };
  };

  let picks = 0;
  const PICKED_ICON = letterIcon("★", "#A10808");
  const changeIcon = (profile: MockProfile, change: IconChange | null) => {
    if (change) profile.customIcon = change.kind === "set" ? PICKED_ICON : undefined;
  };
  const rename = (profile: MockProfile, name: string) => {
    if (profile.name === name) return;
    if (!profile.members) backups.set(name, backups.get(profile.name) ?? []);
    favorites.set(name, favorites.get(profile.name) ?? false);
    if (MOCK_ICON_COLORS[profile.name]) MOCK_ICON_COLORS[name] = MOCK_ICON_COLORS[profile.name];
    for (const group of PROFILES) group.members = group.members?.map((member) => (member === profile.name ? name : member));
    profile.name = name;
  };

  const iconUrl = (id: string, key: string, _size: number, automatic?: boolean) =>
    key.startsWith("data:") && !automatic ? key : letterIcon(id[0]?.toUpperCase() ?? "?", MOCK_ICON_COLORS[id] ?? "#777777");
  const toasts = mockToasts((game, size) => iconUrl(game.id, game.icon, size));
  const gameOf = (name: string) => ({ id: name, icon: "mock" });
  /** A program for every game but one, to see the question for its name. */
  const programOf = (name: string) => (name === "Frostbite Harbor" ? null : `${name.replace(/ /g, "")}.exe`);
  const autoProfiles = () => PROFILES.filter((profile) => profile.auto?.enabled).map((profile) => profile.name);
  const cloudReady = ["ready", "full"].includes(choice.get("cloud") ?? "");

  /** A pretended automatic backup, with its upload. */
  const automatic = async (name: string) => {
    await sleep(4000);
    const profile = PROFILES.find((row) => row.name === name);
    if (!profile?.auto?.enabled) return;
    const row = makeBackup(name, Date.now());
    const rows = [row, ...(backups.get(name) ?? [])].slice(0, 5);
    backups.set(name, rows);
    autoListeners.forEach((listener) => listener({ type: "backupDone", profile: name, archive: row.path }));
    const notice: Notice = { kind: "autoBackup", profile: name, error: null, kept: rows.length, maxBackups: 5 };
    const toast = toasts.show({ notice, game: gameOf(name), cloud: null, durationMs: 15_000 });
    if (!profile.auto.syncOnline) return;
    await sleep(1000);
    toasts.setCloud(toast, { state: "uploading", provider: "google_drive" });
    await sleep(3000);
    toasts.setCloud(toast, { state: "synced", provider: "google_drive" });
  };

  /** `?notify=missing`: save folders that disappeared. */
  const showMissingNotices = () => {
    const show = (driveAway: boolean, partly: boolean, ...names: string[]) =>
      toasts.show({
        notice: { kind: "savesMissing", driveAway, profiles: names.map((name) => ({ name, partly })) },
        game: names.length === 1 ? gameOf(names[0]!) : null,
        cloud: null,
        durationMs: 60_000,
      });
    const many = ["Pixel Knights", "Neon Drift", "Tidal Echo", "Ember Tactics", "Rune Forge", "Lunar Farm", "Quiet Meadow"];
    show(false, false, "Starfall Odyssey");
    show(false, false, ...many);
    show(false, true, "Pixel Knights");
    show(true, false, "Neon Drift");
    show(true, false, ...many);
  };

  /** `?notify`: one of each kind (three at a time, the others follow). */
  const showEveryNotice = () => {
    const shortcut = (name: string, ok: boolean, results: ProfileOutcome[]): Notice => ({
      kind: "shortcut",
      result: { requested: name, profile: name, ok, error: null, report: { results, cancelled: false } },
    });
    const failed = (profile: string): ProfileOutcome => ({
      ...outcome(profile, ""),
      status: "failed",
      code: "pathsMissing",
      message: "the save folder was not found",
      kept: null,
    });
    const long = 60_000;
    const show = (notice: Notice, game: string | null, state?: "uploading" | "synced" | "failed") =>
      toasts.show({
        notice,
        game: game ? gameOf(game) : null,
        cloud: state ? { state, provider: "google_drive" } : null,
        durationMs: long,
      });
    const auto = (profile: string, kept: number): Notice => ({ kind: "autoBackup", profile, error: null, kept, maxBackups: 5 });
    show(shortcut("Starfall Odyssey", true, [outcome("Starfall Odyssey", "")]), "Starfall Odyssey");
    show(auto("Pixel Knights", 2), "Pixel Knights", "synced");
    show(shortcut("Neon Drift", false, [failed("Neon Drift")]), null);
    show(auto("Tidal Echo", 5), "Tidal Echo", "uploading");
    show(auto("Ember Tactics", 7), null, "failed");
    show(
      { kind: "autoBackup", profile: "Rune Forge", error: { code: "tooBig", message: "" }, kept: null, maxBackups: null },
      "Rune Forge",
    );
    show(
      {
        kind: "uploadFailed",
        profile: "Lunar Farm",
        provider: "ftp",
        error: { code: "cloudAuth", message: "wrong password" },
      },
      "Lunar Farm",
    );
    show(shortcut("Weekend Pack", false, [outcome("Rune Forge", ""), failed("Tidal Echo")]), null);
    show({ kind: "sync", provider: "google_drive", uploaded: 3, error: null }, null);
    show({ kind: "sync", provider: "webdav", uploaded: 0, error: { code: "cloudConnect", message: "timed out" } }, null);
    show(
      { kind: "autoBackup", profile: "Quiet Meadow", error: { code: "io", message: "the disk is full" }, kept: null, maxBackups: null },
      "Quiet Meadow",
    );
  };

  const runner: RunnerState =
    choice.get("auto") === "other"
      ? { state: "otherProgram" }
      : choice.get("auto") === "failed"
        ? { state: "failed", error: { code: "io", message: "cannot write auto_backup.lock", details: [] } }
        : { state: "running" };

  const start = choice.get("autostart");
  let autostart: AutostartState = {
    view:
      start === "unsupported"
        ? null
        : {
            on: false,
            entry: start === "copy" ? '"C:\\Old\\SaveState.exe" --minimized' : null,
            otherProgram: start === "copy",
            turnedOffBySystem: start === "taskmanager",
            location: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
          },
    problem:
      start === "unsupported"
        ? { code: "autostartUnsupported", message: "no autostart here", details: [] }
        : start === "sandbox"
          ? { code: "notWithSandbox", message: "not with a sandbox", details: [] }
          : null,
  };

  const names = (ids: string[]) =>
    ids.flatMap((id) => PROFILES.find((profile) => profile.name === id)?.members ?? [id]);

  const zipTargets = (request: RestoreRequest): string[] => {
    if (request.kind === "latest") return names(request.profiles);
    if (request.kind === "archive") return [request.profile];
    const code = choice.get("zip");
    if (code) throw { code, message: "mock" };
    return ["Comet Harbor"];
  };
  const job = async (kind: "backup" | "restore", profiles: string[], work: (name: string) => ProfileOutcome) => {
    emit({ type: "jobStarted", kind, profiles, bytes: profiles.length * 200_000 });
    const results: ProfileOutcome[] = [];
    for (const [index, name] of profiles.entries()) {
      for (let step = 1; step <= 4; step += 1) {
        await sleep(120);
        emit({ type: "jobProgress", kind, done: index * 4 + step, total: profiles.length * 4 });
      }
      const outcome = work(name);
      results.push(outcome);
      emit({ type: "profileFinished", kind, profile: name, ok: outcome.status === "done" });
    }
    emit({ type: "jobFinished", kind });
    return { results, cancelled: false } satisfies JobReport;
  };

  const outcome = (profile: string, archive: string): ProfileOutcome => ({
    profile,
    status: "done",
    code: null,
    message: null,
    details: [],
    sizes: [],
    notes: [],
    archive,
    kept: backups.get(profile)?.length ?? null,
    maxBackups: 5,
    files: 3,
    bytes: 200_000,
  });

  const updateSettings = async (edit: SettingsEdit) => {
    if (!edit.backupBaseDir.trim()) throw { code: "pathEmpty", message: "empty", details: [] };
    if (edit.backupBaseDir.includes("new") && !edit.createDir) {
      throw { code: "pathNotFound", message: "missing", details: [edit.backupBaseDir] };
    }
    settings = { ...settings, ...edit };
    if (edit.disableAutoBackup) for (const profile of PROFILES) if (profile.auto) profile.auto.enabled = false;
    return false;
  };

  const cloud = mockCloud(choice.get("cloud"), {
    profiles: () => PROFILES.filter((row) => !PROFILES.some((group) => group.members?.includes(row.name))).map(rowOf),
    count: (name) => backups.get(name)?.length ?? 0,
    addProfile: (name) => {
      PROFILES.push({ name, favorite: false, backups: [] });
      backups.set(name, [makeBackup(name, BASE)]);
    },
    emit,
  });

  return {
    ...ownThemes,
    real: false,
    windowReady: async () => {
      if (choice.get("notify") === "missing") showMissingNotices();
      else if (choice.has("notify")) showEveryNotice();
      return 0;
    },
    appInfo: async (): Promise<AppInfo> => ({
      version: "4.0.0-alpha.0",
      configDir: "C:\\Mock\\config",
      configLocation: "explicit",
      sandboxRoot: "C:\\Mock",
      backupDir: "C:\\Mock\\Backups",
      theme: themes.side,
      themeDark: themes.dark,
      themeLight: themes.light,
      language: settings.language,
      showProfileIcons: true,
      problems: ["Browser preview: fake profiles, nothing is saved."],
    }),
    // Members of a group are not rows of their own (as in 3.x).
    listProfiles: async (withoutBackups) => {
      if (choice.has("empty")) return [];
      const rows = PROFILES.filter((profile) => !PROFILES.some((group) => group.members?.includes(profile.name)))
        .map(rowOf)
        .sort(
          (a, b) => Number(b.favorite) - Number(a.favorite) || a.name.toLowerCase().localeCompare(b.name.toLowerCase()),
        );
      if (withoutBackups) return rows.map((row) => ({ ...row, backupCount: 0, lastBackup: null }));
      if (choice.has("slowlist")) await sleep(3000);
      return rows;
    },
    listBackups: async (profile) => [...(backups.get(profile) ?? [])],
    setFavorite: async (profile, favorite) => {
      favorites.set(profile, favorite);
    },
    setLock: async (profile, archive) => {
      for (const row of backups.get(profile) ?? []) row.locked = row.path === archive;
    },
    deleteBackups: async (profile, archives) => {
      const rows = backups.get(profile) ?? [];
      const keptLocked = rows.filter((row) => row.locked && archives.includes(row.path)).map((row) => row.path);
      const deleted = rows.filter((row) => !row.locked && archives.includes(row.path)).map((row) => row.path);
      backups.set(profile, rows.filter((row) => !deleted.includes(row.path)));
      return { deleted, keptLocked, failed: [] };
    },
    setTheme: async (side, id) => {
      themes.side = side;
      if (id) themes[side] = id;
    },
    runBackup: async (request) => {
      const targets = request.all
        ? PROFILES.filter((profile) => !profile.members).map((profile) => profile.name)
        : names(request.profiles);
      const failure = choice.get("fail");
      return job("backup", targets, (name) => {
        // `?fail=tooBig`: every other backup does not work, with that code.
        if (failure !== null && (targets.length === 1 || name.length % 2 === 0)) {
          const sizes = [1_610_612_736, 524_288_000];
          return { ...outcome(name, ""), status: "failed", code: failure || "tooBig", message: "engine words", archive: null, sizes };
        }
        const row = makeBackup(name, Date.now());
        const rows = [row, ...(backups.get(name) ?? [])];
        backups.set(name, rows.slice(0, 5));
        return outcome(name, row.path);
      });
    },
    previewRestore: async (request: RestoreRequest) => {
      const targets = zipTargets(request);
      return {
        restores: targets
          .filter((name) => request.kind !== "latest" || (backups.get(name) ?? []).length > 0)
          .map((name) => ({
            profile: name,
            archive: request.kind === "latest" ? (backups.get(name)?.[0]?.path ?? "") : request.archive,
            files: 3,
            bytes: 200_000,
            targets: [{ destination: `C:\\Users\\Player\\Saved Games\\${name}`, files: 3, replaced: true }],
            otherProfile: null,
            xemu: false,
          })),
        skipped: [],
      };
    },
    // `?xemu` (ready), `?xemu=missing`, `?xemu=xemuRunning`, `?xemu=unusable`.
    restoreDisk: async () => {
      const asked = choice.get("xemu");
      if (asked === null) return null;
      const states = ["missing", "xemuRunning", "unusable"] as const;
      const state = states.find((name) => name === asked) ?? "ready";
      return {
        path: "D:\\Emulators\\xemu\\xbox_hdd.qcow2",
        state,
        code: state === "ready" ? null : state === "xemuRunning" ? "xemuRunning" : "xemu",
      };
    },
    runRestore: async (request) => {
      const targets = zipTargets(request);
      return job("restore", targets, (name) =>
        outcome(name, request.kind === "latest" ? (backups.get(name)?.[0]?.path ?? "") : request.archive),
      );
    },
    ...mockController(choice.get("pad"), () => settings.minimizeToTray || autoProfiles().length > 0),
    ...cloud,
    cancelJob: async () => {
      searchStopped = true;
      await cloud.cancelJob();
    },
    ...mockSetup(choice, {
      settings: updateSettings,
      language: (code) => {
        settings = { ...settings, language: code };
      },
      portable: (on) => {
        settings = { ...settings, portable: on };
      },
    }),
    ...mockGames(choice, {
      rows: () => PROFILES.map(rowOf),
      add: (name) => {
        PROFILES.push({ name, favorite: false, backups: [] });
        backups.set(name, []);
      },
    }),
    openBackupFolder: async () => {},
    openSaveFolder: async () => {},
    // `?zip`: a ZIP of a profile that is not here, `?zip=<code>`: refused.
    pickZip: async () => (choice.get("zip") === null ? null : "D:\\Old Backups\\Backup_Comet Harbor_20261103_211500.zip"),
    pickFolder: async () => "C:\\Users\\Player\\Saved Games\\Mock Game",
    // The browser gives no paths: the file names stand for them.
    droppedPaths: async (files) => files.map((file) => file.name),
    identifyDrop: async (drop) => {
      const file = drop.paths[0] ?? drop.uris[0];
      if (!file) return { kind: "ignored" };
      if (/backup/i.test(file)) return { kind: "message", code: "ownShortcut", values: drop.paths };
      if (/nogames/i.test(file)) return { kind: "message", code: "emulatorNoGames", values: ["PCSX2"] };
      const games = mockGamesDrop(drop.paths, (name) => PROFILES.some((profile) => profile.name === name));
      if (games) return games;
      const name = file.replace(/^.*[\\/]/, "").replace(/\.[^.]*$/, "");
      // A dropped yuzu-family program: its games (as the ss-service test).
      const emulator = /(yuzu|citron|eden|eglantine|lichii|shadps4|rpcs3|xenia|azahar)/i.exec(name)?.[1].toLowerCase();
      if (emulator) {
        return {
          kind: "emulator",
          key: emulator,
          name: MOCK_EMULATORS[emulator] ?? emulator,
          executable: file,
          games: MOCK_CHOICES[emulator] ?? (/shadps4|rpcs3/.test(emulator) ? mockTwoUsers() : mockEmulatorGames()),
          target: file,
          asksRomFolder: false,
          romFolder: null,
        };
      }
      // A dropped melonDS: the ROM folder question (no saves found).
      if (/melonds/i.test(name)) {
        return { kind: "romFolder", key: "melonds", name: "melonDS", executable: file, target: file, searched: null };
      }
      const existing = PROFILES.some((profile) => profile.name === name) ? "profile" : null;
      return {
        kind: "game",
        request: { profileName: name, installDir: null, steamAppId: null, executable: file, withSteamGames: false },
        existing,
      };
    },
    // Two folders, as the 3.4 screenshot drop-path-choice.png.
    detectSavePaths: async (request) => {
      const name = request.profileName;
      searchStopped = false;
      // A name with "slow": a search long enough to press Cancel.
      for (let step = 0; step < (/slow/i.test(name) ? 200 : 6); step += 1) {
        await sleep(100);
        if (searchStopped) return { status: "interrupted" };
      }
      return {
        status: "found",
        paths: [
          { path: `C:\\Users\\Player\\Saved Games\\${name}`, prefix: "Saved Games", rest: `\\${name}`, score: 1250, hasSaves: true },
          { path: `C:\\Users\\Player\\AppData\\Local\\${name}`, prefix: "AppData", rest: `\\Local\\${name}`, score: 640, hasSaves: false },
        ],
      };
    },
    checkNewProfileName: async (typed) => {
      const name = typed.trim().replace(/[\\/:*?"<>|]/g, "").trim();
      if (!typed.trim()) throw { code: "profileNameEmpty", message: "the profile name is empty", details: [] };
      if (!name) throw { code: "invalidProfileName", message: "invalid name", details: [typed.trim()] };
      if (PROFILES.some((row) => row.name === name)) throw { code: "profileExists", message: "exists", details: [name] };
      return name;
    },
    // The mock ROM folder has no melonDS saves: the question comes back.
    emulatorRomFolder: async (request) => {
      await sleep(300);
      return {
        kind: "romFolder",
        key: request.key,
        name: "melonDS",
        executable: request.target,
        target: request.target,
        searched: request.folder,
      };
    },
    // What the next drop shows: the games without the folder, or the question.
    forgetRomFolder: async ({ key, target }) => {
      await sleep(300);
      const next = mockGamesDrop([target.replace(/ ?roms/i, "")], () => false);
      return next ?? { kind: "romFolder", key, name: "SameBoy", executable: target, target, searched: null };
    },
    createEmulatorProfiles: async (request) => {
      const added: string[] = [];
      let skipped = 0;
      for (const game of request.games) {
        const name = `${request.key} - ${game.name}`;
        if (PROFILES.some((row) => row.name === name)) {
          skipped += 1;
          continue;
        }
        PROFILES.push({ name, favorite: false, backups: [] });
        backups.set(name, []);
        added.push(name);
      }
      // `?joined`: the profile was there with only one memory card.
      const joined = choice.has("joined") ? [{ id: PROFILES[0].name, name: PROFILES[0].name }] : [];
      return joined.length ? { added: [], joined, skipped: 0 } : { added, joined, skipped };
    },
    createProfile: async (profile) => {
      if (!profile.path.trim()) throw { code: "pathEmpty", message: "the save path is empty", details: [] };
      if (!PROFILES.some((row) => row.name === profile.name)) {
        PROFILES.push({ name: profile.name, favorite: false, backups: [] });
        backups.set(profile.name, []);
      }
      return profile.name;
    },
    profileForEdit: async (id) => {
      const profile = PROFILES.find((row) => row.name === id && !row.members);
      if (!profile) throw { code: "unknownProfile", message: "no profile", details: [id] };
      const own = profile.overrides;
      return {
        id: profile.name,
        name: profile.name,
        path: savePath(profile.name),
        pathWarning: profile.name === "Quiet Meadow" ? "missing" : null,
        overrides: {
          enabled: Boolean(own),
          maxBackups: own?.maxBackups ?? settings.maxBackups,
          compression: own?.compression ?? settings.compression,
          maxSourceSizeMb: own?.maxSourceSizeMb ?? settings.maxSourceSizeMb,
          checkFreeSpace: own?.checkFreeSpace ?? settings.checkFreeSpace,
        },
        autoBackup: profile.auto ?? {
          enabled: false,
          mode: "process_close",
          intervalMinutes: 60,
          processNames: [],
          syncOnline: false,
        },
        detectedProcess: programOf(profile.name),
        hasCustomIcon: Boolean(profile.customIcon),
      };
    },
    updateProfile: async (edit) => {
      const profile = PROFILES.find((row) => row.name === edit.id);
      if (!profile) throw { code: "unknownProfile", message: "no profile", details: [edit.id] };
      const name = edit.name.trim();
      if (!name) throw { code: "invalidProfileName", message: "invalid name", details: [edit.name] };
      if (PROFILES.some((row) => row !== profile && row.name === name)) {
        throw { code: "profileExists", message: "exists", details: [name] };
      }
      if (!edit.path.trim()) throw { code: "pathEmpty", message: "the save path is empty", details: [] };
      if (edit.path.toLowerCase().startsWith("c:\\mock\\backups")) {
        throw { code: "pathInsideBackup", message: "inside", details: [edit.path] };
      }
      if (edit.autoBackup) {
        const { enabled, mode, processNames, intervalMinutes, syncOnline } = edit.autoBackup;
        if (enabled && mode === "process_close" && processNames.length === 0) {
          throw { code: "noGameProcess", message: "no program", details: [] };
        }
        const minutes = syncOnline ? Math.max(15, intervalMinutes) : intervalMinutes;
        profile.auto = { ...edit.autoBackup, intervalMinutes: minutes };
        if (enabled) void automatic(name);
      }
      changeIcon(profile, edit.icon);
      rename(profile, name);
      if (edit.overrides.enabled) {
        const { maxBackups, compression, maxSourceSizeMb, checkFreeSpace } = edit.overrides;
        profile.overrides = { maxBackups, compression, maxSourceSizeMb, checkFreeSpace };
      } else {
        profile.overrides = undefined;
      }
      return name;
    },
    settingsForEdit: async () => ({ ...settings, autoBackupProfiles: autoProfiles() }),
    updateSettings,
    setLanguage: async (code) => {
      settings = { ...settings, language: code };
    },
    deleteProfiles: async (ids) => {
      const deleted = [];
      for (const id of ids) {
        const index = PROFILES.findIndex((row) => row.name === id);
        if (index < 0) continue;
        const [gone] = PROFILES.splice(index, 1);
        const kept = backups.get(id)?.length ?? 0;
        deleted.push({
          name: gone.name,
          wasGroup: Boolean(gone.members),
          ungrouped: gone.members ?? [],
          groupDeleted: null,
          backupFolder: gone.members ? null : `C:\\Mock\\Backups\\${gone.name}`,
          backupFolderRemoved: !gone.members && kept === 0,
          backupsKept: kept,
        });
      }
      return { deleted, failed: [] };
    },
    setNote: async (id, text) => {
      const profile = PROFILES.find((row) => row.name === id);
      if (profile) profile.note = text.trim() || undefined;
    },
    groupForEdit: async (id) => {
      const group = PROFILES.find((row) => row.name === id && row.members);
      if (id !== null && !group) throw { code: "notAGroup", message: "not a group", details: [id] };
      const defaults = {
        enabled: false,
        maxBackups: settings.maxBackups,
        compression: settings.compression,
        maxSourceSizeMb: settings.maxSourceSizeMb,
      };
      const free = (name: string) => !PROFILES.some((row) => row !== group && row.members?.includes(name));
      return {
        group: group?.name ?? null,
        name: group?.name ?? "",
        hasCustomIcon: Boolean(group?.customIcon),
        icon: group?.customIcon ?? null,
        profiles: PROFILES.filter((row) => !row.members && free(row.name)).map((row) => ({
          id: row.name,
          name: row.name,
          member: group?.members?.includes(row.name) ?? false,
        })),
        takenNames: PROFILES.filter((row) => row !== group).map((row) => row.name),
        settings: group?.groupSettings ?? defaults,
        defaults,
      };
    },
    createGroup: async (group) => {
      const made: MockProfile = { name: group.name, favorite: false, backups: [], members: group.members };
      changeIcon(made, group.icon);
      PROFILES.push(made);
      return group.name;
    },
    updateGroup: async (edit) => {
      const group = PROFILES.find((row) => row.name === edit.group);
      if (!group) throw { code: "unknownProfile", message: "no group", details: [edit.group] };
      if (edit.members) group.members = edit.members;
      if (edit.settings) group.groupSettings = edit.settings;
      changeIcon(group, edit.icon);
      if (edit.name) rename(group, edit.name);
      return group.name;
    },
    createBackupShortcut: async (id) => `C:\\Mock\\Desktop\\Backup - ${id}.lnk`,
    playniteScript: async (id) =>
      `Start-Process -FilePath "C:\\Mock\\SaveState\\SaveState.exe" -ArgumentList '--backup "${id}"' -WindowStyle Hidden`,
    heroicScript: async (id) => `C:\\Mock\\Backups\\.savestate\\scripts\\savestate_backup_${id.replace(/ /g, "_")}.bat`,
    openScriptsFolder: async () => {},
    // Every other pick is a file that is not a picture, to see the message.
    pickIcon: async () => {
      picks += 1;
      return picks % 2 ? "C:\\Mock\\picture.png" : "C:\\Mock\\notes.txt";
    },
    iconPreview: async (path) => {
      if (path.endsWith(".txt")) throw { code: "icon", message: "not a picture", details: [] };
      return PICKED_ICON;
    },
    iconUrl,
    setMinimizeToTray: async (on) => {
      settings = { ...settings, minimizeToTray: on };
    },
    runningPrograms: async () => {
      await sleep(400);
      return ["StarfallOdyssey.exe", "chrome.exe", "Discord.exe", "obs64.exe", "Photoshop.exe", "SpotifyWidgetProvider.exe", "vlc.exe"];
    },
    onlineSync: async () => ({
      available: cloudReady,
      provider: "google_drive",
      code: cloudReady ? null : "cloudLoginNeeded",
    }),
    autostartState: async () => autostart,
    setAutostart: async (on) => {
      const view = { on: on && start !== "taskmanager", entry: on ? "SaveState.exe --minimized" : null };
      const now = { otherProgram: false, turnedOffBySystem: on && start === "taskmanager", location: "", ...view };
      autostart = { view: now, problem: null };
      return now;
    },
    autoBackupState: async () => runner,
    setTrayWords: async () => {},
    showToast: async ({ ok, title, message, game, durationMs }) => {
      toasts.show({
        notice: { kind: "message", ok: ok ?? null, title, message },
        game: game ?? null,
        cloud: null,
        durationMs: durationMs ?? 12_000,
      });
    },
    onEvent: async (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    onAutoBackup: async (listener) => {
      autoListeners.add(listener);
      return () => autoListeners.delete(listener);
    },
    onAutoBackupState: async () => () => {},
    onHiddenToTray: async (listener) => {
      hiddenListeners.add(listener);
      return () => hiddenListeners.delete(listener);
    },
    onShortcutBackup: async () => () => {},
    minimize: async () => {},
    // The window stays: only the note of the tray is shown.
    close: async () => {
      const { minimizeToTray, periodicSync } = settings;
      const why = { minimizeToTray, periodicSync, autoBackup: autoProfiles() };
      if (minimizeToTray || why.autoBackup.length > 0) hiddenListeners.forEach((listener) => listener(why));
    },
    startDragging: async () => {},
    startResizing: async () => {},
  };
}

const place = (kind: EmulatorPlace["kind"], name: string, more: Partial<EmulatorPlace> = {}): EmulatorPlace => ({
  kind,
  name,
  profile: null,
  user: null,
  folder: null,
  ...more,
});

/** A game with saves in more folders: the list has the one to use, nothing to choose. */
function mockOneOfTwo(name: string, one: EmulatorPlace): EmulatorGameGroup {
  const option = { id: `mock_${name}`, name, titleId: `mock_${name}`, label: "", savePath: `D:\\Emulators\\${name}`, place: one, lastSaved: 1765700000 };
  return { name, page: null, options: [option] };
}

const MOCK_CHOICES: Record<string, EmulatorGameGroup[]> = {
  xenia: [mockOneOfTwo("Moss Kingdom", place("emulator", "Xenia Canary"))],
  azahar: [mockOneOfTwo("Paper Harbor", place("emulator", "Azahar"))],
};

/** PS3 or PS4 games: one of them saved by two users, one with a name and one without. */
function mockTwoUsers(): EmulatorGameGroup[] {
  const game = (name: string, titleId: string, user: number, label: string | null): EmulatorGameGroup => {
    const shown = label ? `${name} (${label})` : name;
    const savePath = `D:\\Emulators\\user\\savedata\\${user}\\${titleId}`;
    const option = { id: `${titleId}_${user}`, name: shown, titleId, label: label ?? "", savePath, place: null, lastSaved: 1765700000 };
    return { name: shown, page: null, options: [option] };
  };
  return [
    game("Ember Trials", "CUSA10001", 1, "Giulia"),
    game("Ember Trials", "CUSA10001", 2, "user 2"),
    mockOneOfTwo("Paper Harbor", place("newer", "ShadPS4")),
  ];
}

/** The names of the emulators, as the registry of `ss-emulators` has them. */
const MOCK_EMULATORS: Record<string, string> = {
  yuzu: "Yuzu",
  citron: "Citron",
  eden: "Eden",
  eglantine: "Eglantine",
  lichii: "Lichii",
  shadps4: "ShadPS4",
  rpcs3: "RPCS3",
  xenia: "Xenia",
  azahar: "Azahar",
};

/** Switch games of a dropped yuzu: one in two folders, one never saved. */
function mockEmulatorGames(): EmulatorGameGroup[] {
  const user = "97A1DAE861CD445AB9645267B3AB99BE";
  const save = (folder: string, id: string) => `C:\\Users\\Player\\AppData\\Roaming\\${folder}\\nand\\user\\save\\0000000000000000\\${user}\\${id}`;
  const game = (name: string, titleId: string, label: string, folder: string, lastSaved: number | null, one: EmulatorPlace | null = null): EmulatorGameView => ({
    id: `${titleId}_${label.replace(/ /g, "_")}`,
    name: `${name} (${label})`,
    titleId,
    label,
    savePath: save(folder, titleId),
    place: one,
    lastSaved,
  });
  return [
    { name: "Crystal Shores", page: null, options: [game("Crystal Shores", "0100000000A10000", "Yuzu Folder", "yuzu", 1765700000)] },
    {
      name: "Thunder Kart 2",
      page: null,
      options: [
        game("Thunder Kart 2", "0100000000B20000", "Citron Folder", "citron", 1765790000, place("emulator", "Citron")),
        game("Thunder Kart 2", "0100000000B20000", "Yuzu Folder", "yuzu", 1765000000, place("emulator", "Yuzu")),
      ],
    },
    { name: "Velvet Knights", page: null, options: [game("Velvet Knights", "0100000000C30000", "Yuzu Folder", "yuzu", null)] },
  ];
}
