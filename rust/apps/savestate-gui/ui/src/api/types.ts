// types.ts — what ss-service sends (crates/ss-service/src/views.rs).
// Names match the Rust structs, in camelCase. Dates are local times in ISO
// form ("2026-12-12T09:20:00"); common/format.ts shows them.

export type Theme = "dark" | "light";

export interface ErrorView {
  code: string;
  message: string;
  details: string[];
}

export interface AppInfo {
  version: string;
  configDir: string;
  configLocation: string;
  sandboxRoot: string | null;
  backupDir: string;
  theme: string;
  language: string;
  showProfileIcons: boolean;
  problems: string[];
}

export interface MemberRow {
  id: string;
  name: string;
  unsupported: string | null;
}

export interface ProfileRow {
  id: string;
  name: string;
  isGroup: boolean;
  favorite: boolean;
  note: string | null;
  /** Set when the profile may have an icon (`Service.iconUrl`); changes with it. */
  icon: string | null;
  backupCount: number;
  lastBackup: string | null;
  members: MemberRow[];
  unsupported: string | null;
  listError: string | null;
}

export interface BackupRow {
  path: string;
  fileName: string;
  time: string;
  size: number;
  locked: boolean;
  note: string | null;
}

export type OutcomeStatus = "done" | "failed" | "skipped";

export interface ProfileOutcome {
  profile: string;
  status: OutcomeStatus;
  code: string | null;
  message: string | null;
  details: string[];
  archive: string | null;
  kept: number | null;
  maxBackups: number | null;
  files: number | null;
  bytes: number | null;
}

export interface JobReport {
  results: ProfileOutcome[];
  cancelled: boolean;
}

export interface TargetView {
  destination: string;
  files: number;
  replaced: boolean;
}

export interface RestorePlanView {
  profile: string;
  archive: string;
  files: number;
  bytes: number;
  targets: TargetView[];
  otherProfile: string | null;
}

export interface RestorePreview {
  restores: RestorePlanView[];
  skipped: ProfileOutcome[];
}

export interface DeleteReport {
  deleted: string[];
  keptLocked: string[];
  failed: [string, string][];
}

export interface BackupRequest {
  profiles: string[];
  all: boolean;
  skipMissing?: boolean;
  skipUnreadable?: boolean;
}

export type RestoreRequest =
  | { kind: "archive"; profile: string; archive: string }
  | { kind: "latest"; profiles: string[] };

export type JobKind = "backup" | "restore" | "cloud";

export type ServiceEvent =
  | { type: "jobStarted"; kind: JobKind; profiles: string[]; bytes: number }
  | { type: "jobProgress"; kind: JobKind; done: number; total: number }
  | { type: "profileFinished"; kind: JobKind; profile: string; ok: boolean }
  | { type: "jobFinished"; kind: JobKind };

/** The game whose icon a notification shows. */
export interface ToastGame {
  id: string;
  /** `ProfileRow.icon`. */
  icon: string;
}

/** A notification with words of the page (src/commands.rs `ToastArgs`). */
export interface ToastArgs {
  /** The green or red mark; missing = plain information. */
  ok?: boolean;
  title: string;
  message: string;
  game?: ToastGame;
  durationMs?: number;
}

/** What went wrong: a stable code and the English text. */
export interface Problem {
  code: string;
  message: string;
}

/** The result of `--backup` (ss-service `ShortcutBackupView`). */
export interface ShortcutBackupView {
  /** The name the shortcut passed. */
  requested: string;
  profile: string | null;
  ok: boolean;
  error: ErrorView | null;
  report: JobReport | null;
}

/** What a notification tells (src/toast.rs `Notice`): the page writes the words. */
export type Notice =
  | { kind: "message"; ok: boolean | null; title: string; message: string }
  | { kind: "autoBackup"; profile: string; error: Problem | null; kept: number | null; maxBackups: number | null }
  | { kind: "uploadFailed"; profile: string; provider: string; error: Problem }
  | { kind: "shortcut"; result: ShortcutBackupView };

export type CloudState = "uploading" | "synced" | "failed";

/** Everything one notification window needs (src/toast.rs `ToastContent`). */
export interface ToastContent {
  notice: Notice;
  game: ToastGame | null;
  /** The upload of this automatic backup; `provider` = `active_provider`. */
  cloud: { state: CloudState; provider: string } | null;
  durationMs: number;
  theme: string;
  /** "auto" or a language code. */
  language: string;
  /** Wayland: the desktop shows the text, not this page. */
  native: boolean;
}

/** Who makes the automatic backups (src/background.rs `RunnerState`). */
export type RunnerState =
  | { state: "waiting" }
  | { state: "running" }
  /** Another SaveState (its window or the CLI) makes them. */
  | { state: "otherProgram" }
  | { state: "failed"; error: ErrorView };

/** The events of the scheduler the page uses (ss-scheduler `SchedulerEvent`). */
export type SchedulerEvent =
  | { type: "backupDone"; profile: string; archive: string }
  | { type: "backupNotDone"; profile: string; code: string; message: string; retryInSeconds: number | null }
  | { type: "uploadNotDone"; folders: string[]; code: string; message: string; retryInSeconds: number | null }
  | { type: "processListFailed"; message: string }
  | { type: "watching" | "gameStarted" | "gameClosed" | "unchanged" | "inUse" }
  | { type: "uploadDone" | "uploadWaiting" | "syncDone" | "syncNotDone" | "resumed" };

/** Why SaveState stays open in the tray (ss-service `BackgroundView`). */
export interface BackgroundView {
  minimizeToTray: boolean;
  /** Names of the profiles with automatic backup. */
  autoBackup: string[];
  periodicSync: boolean;
}

/** Can automatic backups go to the cloud (ss-service `OnlineSyncView`)? */
export interface OnlineSyncView {
  available: boolean;
  /** The `active_provider` value. */
  provider: string;
  /** What is missing (`cloudNotConfigured`, `cloudLoginNeeded`, ...). */
  code: string | null;
}

/** "Start with the system" as the system has it (ss-service `AutostartView`). */
export interface AutostartView {
  on: boolean;
  entry: string | null;
  /** The entry starts another program (an older copy). */
  otherProgram: boolean;
  /** Turned off in Task Manager or in the desktop settings. */
  turnedOffBySystem: boolean;
  location: string;
}

export interface AutostartState {
  /** null: this system has no such entry, or it cannot be read. */
  view: AutostartView | null;
  /** Why there is no `view`, or why it cannot be changed (a sandbox). */
  problem: ErrorView | null;
}

/** What the page sends after a drop (src/drop_payload.rs `DropArgs`). */
export interface DropArgs {
  text: string | null;
  /** Real file paths (Windows: from WebView2). */
  paths: string[];
  /** Lines of text/uri-list. */
  uris: string[];
}

/** One dropped game (ss-service `GameRequest`). */
export interface GameRequest {
  profileName: string;
  installDir: string | null;
  steamAppId: string | null;
  executable: string | null;
  withSteamGames: boolean;
}

/** What to do after a drop (ss-service `DropView`). */
export type DropView =
  | { kind: "ignored" }
  | { kind: "message"; code: string; values: string[] }
  | { kind: "game"; request: GameRequest; existing: "profile" | "group" | null }
  | EmulatorDropView
  | RomFolderView;

/** A dropped emulator with games (ss-service `DropView::Emulator`). */
export interface EmulatorDropView {
  kind: "emulator";
  key: string;
  /** The emulator's name (`melonDS`). */
  name: string;
  executable: string | null;
  games: EmulatorGameGroup[];
  /** What was dropped (sent back with a chosen ROM folder). */
  target: string;
  /** The emulator can save next to the ROMs: the list offers "Change ROM Folder...". */
  asksRomFolder: boolean;
  /** The ROM folder that was read, if any. */
  romFolder: string | null;
}

/** An emulator saving next to the ROMs with no saves found: ask for the ROM folder (ss-service `DropView::RomFolder`). */
export interface RomFolderView {
  kind: "romFolder";
  key: string;
  /** The emulator's name (`melonDS`). */
  name: string;
  executable: string | null;
  target: string;
  /** The ROM folder just read where no save was found; null on the first question. */
  searched: string | null;
}

/** The ROM folder the user chose (ss-service `RomFolderRequest`). */
export interface RomFolderRequest {
  key: string;
  target: string;
  folder: string;
}

/** One save of one emulator game (ss-service `EmulatorGameView`). */
export interface EmulatorGameView {
  id: string;
  /** 3.x `name`: the game name, with "(Yuzu Folder)" when the emulator adds it. */
  name: string;
  titleId: string;
  /** Data folder of the save (`Yuzu Folder`, ...), in English. */
  label: string;
  savePath: string;
  /** More folders of the same save, backed up in the same profile (PSP/PS3 save slots). */
  extraPaths?: string[];
  /** The folder above the save (Switch user). */
  user: string;
  /** Newest file change, seconds since 1970; null = no files. */
  lastSaved: number | null;
}

/** One row of the emulator game list: its folders, most recently saved first. */
export interface EmulatorGameGroup {
  name: string;
  options: EmulatorGameView[];
}

/** The picked games (ss-service `EmulatorProfiles`). */
export interface EmulatorProfiles {
  key: string;
  executable: string | null;
  games: EmulatorGameView[];
}

/** ss-service `EmulatorProfilesAdded`. */
export interface EmulatorProfilesAdded {
  /** Ids of the new profiles. */
  added: string[];
  /** Games skipped: a profile with that name exists. */
  skipped: number;
}

/** One folder found by the save-folder search (ss-service `FoundPath`). */
export interface FoundPath {
  path: string;
  /** Shown as `prefix` in bold, then `rest` (shortened path). */
  prefix: string;
  rest: string;
  score: number;
  /** true "saves inside", false "no saves detected", null "unknown". */
  hasSaves: boolean | null;
}

/** The save-folder search (ss-service `Detection`). */
export type Detection =
  | { status: "found"; paths: FoundPath[] }
  | { status: "notFound" }
  | { status: "interrupted" }
  | { status: "error"; message: string | null };

export interface NewProfile {
  name: string;
  path: string;
  executable: string | null;
  installDir: string | null;
  overwrite: boolean;
}

/** Backup settings of a profile in the editor (ss-service `OverridesView`). */
export interface OverridesView {
  enabled: boolean;
  maxBackups: number;
  /** "standard", "maximum", "stored" (or the old "fast"). */
  compression: string;
  /** MB, -1 = no limit. */
  maxSourceSizeMb: number;
  checkFreeSpace: boolean;
}

export type AutoBackupMode = "process_close" | "interval_changed" | "interval_fixed";

export interface AutoBackupView {
  enabled: boolean;
  mode: AutoBackupMode;
  intervalMinutes: number;
  processNames: string[];
  syncOnline: boolean;
}

/** Same values, to save them (ss-service `AutoBackupEdit`). */
export type AutoBackupEdit = AutoBackupView;

/** "Edit Profile" (ss-service `ProfileEditView`). */
export interface ProfileEditView {
  id: string;
  name: string;
  path: string;
  pathWarning: "insideBackup" | "missing" | null;
  overrides: OverridesView;
  autoBackup: AutoBackupView;
  /** The program of the game found from the profile ("Game.exe"). */
  detectedProcess: string | null;
  hasCustomIcon: boolean;
}

export interface ProfileEdit {
  id: string;
  name: string;
  path: string;
  overrides: OverridesView;
  /** null = unchanged. */
  autoBackup: AutoBackupEdit | null;
  /** null = the icon stays as it is. */
  icon: IconChange | null;
}

/** The settings panel (ss-service `SettingsView`). */
export interface SettingsView {
  backupBaseDir: string;
  portable: boolean;
  maxSourceSizeMb: number;
  maxBackups: number;
  compression: string;
  checkFreeSpace: boolean;
  checkUpdates: boolean;
  globalDrag: boolean;
  shortenPaths: boolean;
  minimizeToTray: boolean;
  /** Profiles with automatic backup: they need the tray. */
  autoBackupProfiles: string[];
  /** The periodic cloud sync is on: it needs the tray too. */
  periodicSync: boolean;
  showProfileIcons: boolean;
  /** "auto" or a language code. */
  language: string;
}

export interface SettingsEdit {
  backupBaseDir: string;
  createDir: boolean;
  maxBackups: number;
  maxSourceSizeMb: number;
  compression: string;
  checkFreeSpace: boolean;
  shortenPaths: boolean;
  showProfileIcons: boolean;
  minimizeToTray: boolean;
  /** With `minimizeToTray` off: automatic backup goes off on every profile. */
  disableAutoBackup: boolean;
}

/** A new custom icon (a picture, program or shortcut), or back to the automatic one. */
export type IconChange = { kind: "set"; path: string } | { kind: "reset" };

/** What the deletion of one profile did (ss-service `ProfileDeleted`). */
export interface ProfileDeleted {
  name: string;
  wasGroup: boolean;
  /** Members of a deleted group: visible again. */
  ungrouped: string[];
  /** The group that went with its last member. */
  groupDeleted: string | null;
  backupFolder: string | null;
  backupFolderRemoved: boolean;
  backupsKept: number;
}

export interface ProfilesDeleted {
  deleted: ProfileDeleted[];
  failed: ErrorView[];
}

export interface GroupSettingsEdit {
  enabled: boolean;
  maxBackups: number | null;
  compression: string | null;
  maxSourceSizeMb: number | null;
}

/** The group dialog (ss-service `GroupEditView`). */
export interface GroupEditView {
  /** null = a new group. */
  group: string | null;
  name: string;
  hasCustomIcon: boolean;
  icon: string | null;
  profiles: { id: string; name: string; member: boolean }[];
  /** Names the group cannot have. */
  takenNames: string[];
  settings: GroupSettingsEdit;
  defaults: GroupSettingsEdit;
}

export interface NewGroup {
  name: string;
  members: string[];
  settings: GroupSettingsEdit | null;
  icon: IconChange | null;
}

/** null = unchanged. */
export interface GroupEdit extends Omit<NewGroup, "name" | "members"> {
  group: string;
  name: string | null;
  members: string[] | null;
}

/** The names of the file kinds in the icon picker. */
export interface IconFilterNames {
  sources: string;
  images: string;
  programs: string;
  all: string;
}

/** An answer that is not an ErrorView (a broken bridge, a bug) becomes one. */
export function asErrorView(error: unknown): ErrorView {
  if (error && typeof error === "object" && "code" in error && "message" in error) {
    const view = error as Partial<ErrorView>;
    return { code: String(view.code), message: String(view.message), details: view.details ?? [] };
  }
  return { code: "internal", message: String(error), details: [] };
}
