// types.ts — what ss-service sends (crates/ss-service/src/views.rs).
// Names match the Rust structs, in camelCase. Dates are local times in ISO
// form ("2026-12-12T09:20:00"); common/format.ts shows them.

export interface ErrorView {
  /** The words for the user come from it (common/errors.ts). */
  code: string;
  /** English, only for the log. */
  message: string;
  details: string[];
  /** Bytes, in the order of the text of `code`. */
  sizes?: number[];
}

/** A file of the folder of the themes. */
export interface ThemeFile {
  id: string;
  /** null: it cannot be read, the log says why. */
  text: string | null;
}

/** A file chosen in "Import...". */
export interface PickedTheme {
  name: string;
  text: string | null;
  /** The code of an error, when there is no text. */
  problem: string | null;
}

/** The side in use, dark or light, and the theme of each. */
export interface ThemesInUse {
  theme: string;
  themeDark: string;
  themeLight: string;
}

export interface AppInfo {
  version: string;
  configDir: string;
  configLocation: string;
  sandboxRoot: string | null;
  backupDir: string;
  /** "dark" or "light", and the theme of each side (common/theme.ts). */
  theme: string;
  themeDark: string;
  themeLight: string;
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
  /** English, only for the log. */
  message: string | null;
  details: string[];
  /** Bytes, in the order of the text of `code`. */
  sizes: number[];
  notes: OutcomeNote[];
  archive: string | null;
  kept: number | null;
  maxBackups: number | null;
  files: number | null;
  bytes: number | null;
}

/** Something a finished job left undone (ss-service `OutcomeNote`). */
export interface OutcomeNote {
  code: "fileLeftOut" | "oldBackupNotDeleted" | "oldBackupsKept" | "oldSavesNotDeleted";
  path: string | null;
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
  /** It writes into an xemu disk: xemu must stay closed. */
  xemu: boolean;
}

/** The disk of an xemu profile, for the Restore window. */
export interface RestoreDiskView {
  path: string;
  state: "ready" | "missing" | "xemuRunning" | "unusable";
  /** The code of the exact problem, when there is one. */
  code: string | null;
}

export interface RestorePreview {
  restores: RestorePlanView[];
  skipped: ProfileOutcome[];
}

export interface DeleteReport {
  deleted: string[];
  keptLocked: string[];
  /** Path and reason; the reason is only for the log. */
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
  | { kind: "latest"; profiles: string[] }
  /** A ZIP without a profile: it goes where its manifest says. */
  | { kind: "loose"; archive: string };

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
  /** Save folders that disappeared, all found together. */
  | { kind: "savesMissing"; driveAway: boolean; profiles: { name: string; partly: boolean }[] }
  | { kind: "uploadFailed"; profile: string; provider: string; error: Problem }
  /** A sync at start or a periodic one; `uploaded` = how many backups. */
  | { kind: "sync"; provider: string; uploaded: number; error: Problem | null }
  | { kind: "shortcut"; result: ShortcutBackupView };

export type CloudState = "uploading" | "synced" | "failed";

/** Everything one notification window needs (src/toast.rs `ToastContent`). */
export interface ToastContent {
  notice: Notice;
  game: ToastGame | null;
  /** The upload of this automatic backup; `provider` = `active_provider`. */
  cloud: { state: CloudState; provider: string } | null;
  durationMs: number;
  /** As in `AppInfo`. */
  theme: string;
  themeDark: string;
  themeLight: string;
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
  | {
      type: "savesMissing";
      kind: "gone" | "driveAway";
      profiles: { profile: string; paths: string[]; partly: boolean }[];
    }
  | { type: "uploadNotDone"; folders: string[]; code: string; message: string; retryInSeconds: number | null }
  | { type: "processListFailed"; message: string }
  | { type: "watching" | "gameStarted" | "gameClosed" | "unchanged" | "inUse" }
  | { type: "syncDone"; kind: "startup" | "periodic"; uploaded: number }
  | { type: "syncNotDone"; kind: "startup" | "periodic"; code: string; message: string; retryInSeconds: number | null }
  | { type: "uploadDone" | "uploadWaiting" | "resumed" };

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
  | GamesDropView
  | EmulatorDropView
  | RomFolderView;

/** Several games: the "Manage Profiles" list (ss-service `DropView::Games`). */
export interface GamesDropView {
  kind: "games";
  /** The launcher whose library it is; null = several dropped files. */
  launcher: string | null;
  items: GameItem[];
}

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

/** "Forget" next to the ROM folder (ss-service `ForgetRomFolder`). */
export interface ForgetRomFolder {
  key: string;
  target: string;
}

/** The ROM folder the user chose (ss-service `RomFolderRequest`). */
export interface RomFolderRequest {
  key: string;
  target: string;
  folder: string;
}

/** Where one save of a game is (ss-service `PlaceView`): never two the same in one game. */
export interface EmulatorPlace {
  /** The emulator's data folder; the one it uses now, or used before; a name to show as it is. */
  kind: "emulator" | "newer" | "older" | "named";
  name: string;
  /** The console profile, from 1, when there is more than one. */
  profile: number | null;
  /** The start of the user's folder name, when only the user differs. */
  user: string | null;
  /** The folder on the disk, when nothing else tells two places apart. */
  folder: string | null;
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
  /** Where the save is, when the game has more than one folder to choose from. */
  place: EmulatorPlace | null;
  /** The profile name to use when `name` is of a profile with other saves (written by the page). */
  otherName?: string;
  /** Newest file change, seconds since 1970; null = no files. */
  lastSaved: number | null;
}

/** One row of the emulator game list: its folders, most recently saved first. */
export interface EmulatorGameGroup {
  name: string;
  /** RetroArch: the core. ares: the console. The list then starts with a page of these. */
  page: string | null;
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
  /** Profiles made earlier that got more saves of the same game. */
  joined: { id: string; name: string }[];
  /** Games skipped: a profile has their saves or that name. */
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
  /** `message`: English, only for the log. */
  | { status: "error"; message: string | null };

export interface NewProfile {
  name: string;
  path: string;
  executable: string | null;
  installDir: string | null;
  overwrite: boolean;
}

/** The profile a game already has (ss-service `ExistingProfile`). */
export interface ExistingProfile {
  name: string;
  path: string;
}

/** A Steam account of this computer (ss-service `SteamAccountView`). */
export interface SteamAccountView {
  id: string;
  name: string;
  /** Seconds since 1970. */
  lastUsed: number | null;
  /** The one used last. */
  recent: boolean;
}

/** The Steam store answering about the games (ss-service `SteamCloudStep`). */
export type SteamCloudStep =
  | { type: "asking"; appId: string; done: number; total: number }
  | {
      type: "answered";
      row: { appId: string; cloud: boolean | null; asked: boolean };
      done: number;
      total: number;
    };

export interface MinecraftWorldView {
  folderName: string;
  worldName: string;
  path: string;
}

/** The official launcher or a Prism instance (ss-service `MinecraftSourceView`). */
export interface MinecraftSourceView {
  label: string;
  launcher: string;
  saves: string;
  worlds: MinecraftWorldView[];
}

/** One line of "Manage Profiles" (ss-service `GameItem`). */
export interface GameItem {
  name: string;
  /** The dropped file, or the install folder. */
  path: string;
  existing: ExistingProfile | null;
}

/** ss-service `GameSource`. */
export type GameSource = { kind: "items" } | { kind: "steam"; account: string | null } | { kind: "installed" };

export interface GameToAnalyze {
  /** The page's own number for the line. */
  id: number;
  name: string;
  path: string;
  appId: string | null;
}

/** What the search of one game gave (ss-service `GameAnalyzed`). */
export interface GameAnalyzed {
  id: number;
  /** The best folder; null = none found. */
  found: FoundPath | null;
  executable: string | null;
  installDir: string | null;
  /** The profile that saves `found` already, also under another name. */
  existing: ExistingProfile | null;
}

/** The kept list of save folders (ss-service `SaveListView`). */
export interface SaveListView {
  /** The games whose save folders it knows. */
  games: number;
  /** Seconds since 1970. */
  updated: number;
}

/** "Find Games" (ss-service `FoundGamesView`). */
export interface FoundGamesView {
  groups: { launcher: string | null; games: FoundGameView[] }[];
  /** Playnite is open: its games are missing. */
  playniteLocked: boolean;
  /** null: never downloaded. */
  list: SaveListView | null;
}

export interface FoundGameView {
  name: string;
  /** null: found by its saves. */
  installDir: string | null;
  appId: string | null;
  /** null: its saves must be searched. */
  found: FoundPath | null;
  /** The profile it has already: only Steam lists these games too. */
  existing: ExistingProfile | null;
  /** Steam Cloud, of the Steam games; null = not known (yet). */
  cloud: boolean | null;
}

export type AnalysisStep = { type: "started"; id: number } | { type: "finished"; game: GameAnalyzed };

export interface BatchProfile {
  name: string;
  path: string;
  executable: string | null;
  installDir: string | null;
  /** The existing profile that gets this folder: the user agreed. */
  replaces: string | null;
}

/** "Add N profiles": one write (ss-service `BatchProfiles`). */
export interface BatchProfiles {
  profiles: BatchProfile[];
  /** Drop "Play", "Launcher", ".exe"... from the names (files and libraries). */
  cleanNames: boolean;
}

export interface BatchSaved {
  added: { id: string; name: string }[];
  /** Existing profiles with a new folder. */
  updated: { id: string; name: string }[];
  /** Left out, and why; the others are saved. */
  failed: { name: string; error: ErrorView }[];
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
  /** false: started with `--config-dir`, which would win at the next start. */
  portableAvailable: boolean;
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
  checkUpdates: boolean;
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

// ---- Cloud (ss-service cloud.rs, cloud_panel.rs, cloud_setup.rs) ----------

/** The `active_provider` values. */
export type ProviderId = "google_drive" | "smb" | "ftp" | "webdav" | "git" | "romm";

/** The cloud settings panel (ss-service `CloudSyncSettings`). */
export interface CloudSyncSettings {
  autoConnectOnStartup: boolean;
  autoSyncOnStartup: boolean;
  autoSyncEnabled: boolean;
  autoSyncIntervalHours: number;
  /** false = only the profiles that already have a cloud folder. */
  syncAllProfiles: boolean;
  maxCloudBackupsEnabled: boolean;
  maxCloudBackupsCount: number;
  bandwidthLimitEnabled: boolean;
  bandwidthLimitMbps: number;
  maxCloudStorageEnabled: boolean;
  maxCloudStorageGb: number;
  showSyncNotifications: boolean;
}

/** A password goes only to the service: the page learns that one is saved. */
export interface PasswordField {
  passwordSaved: boolean;
  /** What the user typed; null or missing = keep the saved one. */
  password?: string | null;
}

export interface SmbSetup extends PasswordField {
  path: string;
  useCredentials: boolean;
  username: string;
  autoConnect: boolean;
}

export interface FtpSetup extends PasswordField {
  host: string;
  port: number;
  username: string;
  basePath: string;
  useTls: boolean;
  verifySsl: boolean;
  passiveMode: boolean;
  autoConnect: boolean;
}

export interface WebDavSetup extends PasswordField {
  url: string;
  username: string;
  verifySsl: boolean;
  useDigest: boolean;
  autoConnect: boolean;
}

export interface GitSetup {
  repoPath: string;
  remoteUrl: string;
  branch: string;
  autoPush: boolean;
  autoPull: boolean;
  autoConnect: boolean;
}

/** The token is its password. */
export interface RommSetup extends PasswordField {
  url: string;
  verifySsl: boolean;
  autoConnect: boolean;
}

export type ProviderSetup =
  | ({ kind: "smb" } & SmbSetup)
  | ({ kind: "ftp" } & FtpSetup)
  | ({ kind: "webdav" } & WebDavSetup)
  | ({ kind: "git" } & GitSetup)
  | ({ kind: "romm" } & RommSetup);

export interface CloudSetupView {
  activeProvider: ProviderId;
  /** The providers that have what they need to connect. */
  configured: ProviderId[];
  /** The active provider connects when SaveState starts. */
  connectAtStart: boolean;
  /** This build has the Google client. */
  googleAvailable: boolean;
  googleSignedIn: boolean;
  sync: CloudSyncSettings;
  smb: SmbSetup;
  ftp: FtpSetup;
  webdav: WebDavSetup;
  git: GitSetup;
  romm: RommSetup;
  /** Backup folder -> ID of its game in RomM. */
  rommLinks: Record<string, number>;
  /** cloud_settings.json was damaged: where its copy is. */
  corruptCopy: string | null;
  /** Services whose 3.x password could not be read. */
  lostPasswords: string[];
}

/** A game of the RomM library (ss-service `RommGameRow`). */
export interface RommGameRow {
  id: number;
  name: string;
  platform: string;
  file: string;
  /** The backup folder linked to it. */
  linkedTo: string | null;
}

export interface RommGamesView {
  /** The most alike first. */
  games: RommGameRow[];
  /** Also the ones that are not in `games`: too many. */
  total: number;
}

/** A console of RomM, for a new game (ss-service `RommPlatformRow`). */
export interface RommPlatformRow {
  /** null: Windows, which is created with the game. */
  id: number | null;
  name: string;
  windows: boolean;
}

/** A new game, that RomM shows only after a scan (ss-service `RommNewGameView`). */
export interface RommNewGameView {
  platform: number;
  file: string;
  /** "busy": ask again later; "byHand": the user starts it in RomM. */
  scan: "started" | "busy" | "byHand";
}

export interface CloudStorageView {
  total: number | null;
  used: number | null;
  free: number | null;
  /** What the SaveState folder takes. */
  appUsage: number;
}

export interface CloudLocalView {
  folders: { folder: string; backups: number; needsSetup: boolean }[];
  /** A group has the folders of its members. */
  profiles: { id: string; name: string; favorite: boolean; folders: string[]; isGroup: boolean; emulator: boolean }[];
  /** Against the last listing of the cloud; null when there is none. */
  compared: CloudComparedRow[] | null;
}

/** Numbers of backups of a folder, by what a sync would do with them. */
export interface CloudDifference {
  /** What "Upload" would send. */
  toUpload: number;
  /** Newer than the newest one here. */
  toDownload: number;
  /** Same name, another size. */
  different: number;
  /** Only here: above "Limit total cloud storage". */
  noRoom: number;
  /** Only here because of the cloud limit, though not just old. */
  held: number;
  /** Old ones that the cloud limit leaves here on purpose. */
  leftOut: number;
  /** Only in the cloud, not newer than what is here. */
  olderInCloud: number;
  /** Only in the cloud: whether they are newer is not known. */
  unsure: number;
}

/** A folder on the two sides (ss-service `CloudComparedRow`). */
export interface CloudComparedRow extends CloudDifference {
  folder: string;
  /** Nothing to do and no doubt: the only proof for "Up to date". */
  upToDate: boolean;
}

/** A backup folder in the cloud (ss-service `CloudFolderRow`). */
export interface CloudFolderRow {
  name: string;
  backups: number;
  size: number;
  newest: string | null;
  profile: string | null;
  /** false: a name this system cannot use as a folder. */
  usable: boolean;
}

export type CloudDirection = "upload" | "uploadLatest" | "download";

export interface CloudFailure extends Problem {
  folder: string;
  file: string | null;
}

export interface CloudSyncView {
  /** `folder/file`. */
  uploaded: string[];
  downloaded: string[];
  deleted: string[];
  failed: CloudFailure[];
  /** What was left out, with the reason (`rotatedAway`, `storageLimit`, ...). */
  skipped: [string, string][];
  unchanged: number;
  cancelled: boolean;
}

export interface CloudDeleteView {
  deleted: string[];
  failed: CloudFailure[];
  cancelled: boolean;
}

export interface CloudAutoLinkView {
  linked: string[];
  needsSetup: string[];
}

/** "Set Up Downloaded Backup" (ss-service `CloudLinkInfo`). */
export interface CloudLinkInfo {
  folder: string;
  platform: string | null;
  suggestedName: string;
  /** The save paths written in the backup; empty = not readable. */
  paths: string[];
  /** An emulator with a restore format of its own. */
  special: boolean;
  candidates: { id: string; name: string; paths: string[]; emulator: boolean }[];
  /** Id of the candidate to start with. */
  preferred: string | null;
}

/** Exactly one of `profile` (an id) and `newName`. */
export interface CloudLinkRequest {
  folder: string;
  profile: string | null;
  newName: string;
  /** null = the profile keeps its own. */
  savePaths: string[] | null;
}

export interface PageText {
  title: string;
  text: string;
}

/** The words the browser shows at the end of the Google sign-in. */
export interface LoginPages {
  pending: PageText;
  rejected: PageText;
  cancelled: PageText;
  successful: PageText;
}

export interface GoogleAddress {
  url: string;
  /** false: the browser did not start, the user must copy the address. */
  opened: boolean;
}

/** An answer that is not an ErrorView (a broken bridge, a bug) becomes one. */
export function asErrorView(error: unknown): ErrorView {
  if (error && typeof error === "object" && "code" in error && "message" in error) {
    const view = error as Partial<ErrorView>;
    return { code: String(view.code), message: String(view.message), details: view.details ?? [], sizes: view.sizes ?? [] };
  }
  return { code: "internal", message: String(error), details: [] };
}

// ---- The start (ss-service `startup`) --------------------------------------

/** One thing wrong in the configuration: the page has the words. */
export interface ConfigProblem {
  file: string;
  code:
    | "broken"
    | "brokenNotCopied"
    | "unreadable"
    | "tooNew"
    | "profilesUnreadable"
    | "valuesIgnored"
    | "pointerUnreadable";
  /** The copy kept of a broken file. */
  copy: string | null;
  /** English. */
  detail: string;
  items: string[];
  serious: boolean;
}

/** What has to be asked before the Home. */
export type StartupQuestion =
  | { kind: "settingsMissing"; file: string }
  | { kind: "portableFound"; folder: string; perUser: boolean }
  | { kind: "firstLaunch" }
  | { kind: "problems"; problems: ConfigProblem[]; canRestore: boolean }
  | { kind: "backupFolderMissing"; folder: string; elsewhere: string[] }
  /** SaveState does not go on without the copy. `detail` is English. */
  | { kind: "safetyCopyFailed"; folder: string; detail: string }
  /** `copy`: where the files of 3.x were copied (null: told already). */
  | { kind: "from3x"; copy: string | null; running: boolean };

export interface StartupView {
  question: StartupQuestion | null;
  /** Small problems, told once while everything works. */
  notes: ConfigProblem[];
  /** The configuration is in another folder now. */
  restartNeeded: boolean;
}

export interface FirstSetup {
  settings: SettingsEdit;
  /** null = as it is. */
  language: string | null;
  portable: boolean;
  /** Take the configuration found in the backup folder. */
  restore: boolean;
}

/** src/startup.rs `StartupAnswer`. */
export type StartupAnswer =
  | { kind: "retry" | "setUpAgain" | "usePortable" | "refusePortable" | "defaults" | "from3xSeen" }
  | { kind: "save"; setup: FirstSetup }
  | { kind: "restore"; folder: string | null }
  | { kind: "backupFolder"; folder: string; create: boolean };

// ---- Updates (src/updates.rs) ------------------------------------------------

/** The newest release (ss-service `UpdateView`). */
export interface UpdateView {
  current: string;
  latest: string;
  newer: boolean;
  skipped: boolean;
  releaseName: string | null;
  releaseUrl: string | null;
  /** Markdown from outside: only for common/markdown.ts. */
  notes: string | null;
  publishedAt: string | null;
  install: {
    canInstall: boolean;
    program: string | null;
    problemCode: string | null;
    problem: string | null;
    /** Flatpak, Snap, WinGet: the command that updates SaveState. */
    managerCommand: string | null;
  };
}

export type UpdateState = { release: UpdateView | null } & (
  | { state: "idle" | "checking" | "upToDate" | "available" | "downloaded" | "installing" }
  | { state: "downloading"; done: number; total: number }
  | { state: "failed"; error: ErrorView }
);

// ---- The controller (ss-controller, ss-service/controller.rs) ----------------

export type ControllerDirection = "up" | "down" | "left" | "right";

export interface ControllerShortcut {
  /** Up to three; empty: not chosen yet. */
  buttons: string[];
  /** The 3.x value ("backup"), "" for none. */
  action: string;
  /** A name; "" for the selected profile. */
  targetProfile: string;
  /** "Active when app is closed (system tray)". */
  inBackground: boolean;
  /** Fields of another version, given back as they are. */
  extra: Record<string, unknown>;
}

export interface ControllerSettings {
  enabled: boolean;
  /** Button to action; "" turns the button off. */
  mappings: Record<string, string>;
  shortcuts: ControllerShortcut[];
}

export interface ControllerState {
  settings: ControllerSettings;
  /** How many; null: the support is off. */
  connected: number | null;
  /** Closing the window leaves SaveState in the tray. */
  staysInTray: boolean;
}

export type ControllerEvent =
  | { type: "connected"; count: number }
  /** The window came to the front, or went away. */
  | { type: "front"; on: boolean }
  | { type: "press"; button: string }
  | { type: "move"; to: ControllerDirection; repeat: boolean }
  | { type: "ltHeld"; on: boolean }
  | { type: "bothTriggers" }
  | { type: "shortcut"; shortcut: ControllerShortcut; background: boolean }
  /** Everything that is down now. */
  | { type: "down"; buttons: string[] };

// ---- The log (ss-log) ----------------------------------------------------------

export type LogLevel = "debug" | "info" | "warning" | "error";

export interface LogLine {
  number: number;
  /** "2026-12-12 23:24:05,718" */
  time: string;
  level: LogLevel;
  text: string;
}

export interface LogView {
  lines: LogLine[];
  /** Developer mode. */
  detailed: boolean;
}
