// service.ts — the only way the page talks to SaveState. In the app every
// call goes to a Tauri command (src/commands.rs), which calls ss-service.
// Opened in a plain browser (pnpm dev, no Tauri) the calls go to mock.ts,
// so the look can be checked without touching any real file.

import type {
  AnalysisStep,
  AppInfo,
  AutostartState,
  AutostartView,
  BackgroundView,
  BackupRequest,
  BackupRow,
  BatchProfiles,
  BatchSaved,
  CloudAutoLinkView,
  CloudDeleteView,
  CloudDirection,
  CloudFolderRow,
  CloudLinkInfo,
  CloudLinkRequest,
  CloudLocalView,
  CloudSetupView,
  CloudStorageView,
  CloudSyncSettings,
  CloudSyncView,
  ControllerEvent,
  ControllerSettings,
  ControllerState,
  DeleteReport,
  Detection,
  DropArgs,
  DropView,
  EmulatorProfiles,
  EmulatorProfilesAdded,
  GameRequest,
  GameSource,
  GameToAnalyze,
  GoogleAddress,
  GroupEdit,
  GroupEditView,
  IconFilterNames,
  JobReport,
  LogLevel,
  LoginPages,
  LogView,
  MinecraftSourceView,
  NewGroup,
  NewProfile,
  OnlineSyncView,
  ProfileEdit,
  ProfileEditView,
  ProfileRow,
  ProfilesDeleted,
  ProviderId,
  ProviderSetup,
  RestorePreview,
  RestoreRequest,
  ForgetRomFolder,
  PickedTheme,
  RomFolderRequest,
  RestoreDiskView,
  RommGameRow,
  RommGamesView,
  RommNewGameView,
  RommPlatformRow,
  RunnerState,
  SchedulerEvent,
  ServiceEvent,
  SettingsEdit,
  SettingsView,
  ShortcutBackupView,
  StartupAnswer,
  StartupView,
  SteamAccountView,
  SteamCloudStep,
  ToastArgs,
  ThemeFile,
  ThemesInUse,
  UpdateState,
  FoundGamesView,
  SaveListView,
} from "./types";
import type { Side } from "../common/themeFile";
import { asErrorView } from "./types";

export interface Service {
  /** True when the calls reach the real service (inside the app). */
  readonly real: boolean;
  /** The page is drawn: the window can be seen. `asks`: a question of the
   *  start is open, so it is shown with `--minimized` too. */
  windowReady(asks: boolean): Promise<number>;
  appInfo(): Promise<AppInfo>;
  /** `withoutBackups`: at once, with no backup counted. */
  listProfiles(withoutBackups?: boolean): Promise<ProfileRow[]>;
  listBackups(profile: string): Promise<BackupRow[]>;
  setFavorite(profile: string, favorite: boolean): Promise<void>;
  setLock(profile: string, archive: string | null): Promise<void>;
  deleteBackups(profile: string, archives: string[]): Promise<DeleteReport>;
  /** The side in use; with `id` also the theme of that side. */
  setTheme(side: Side, id?: string): Promise<void>;
  /** The files as they are: common/theme.ts says which are themes. */
  userThemes(): Promise<ThemeFile[]>;
  /** The system window to open files; null for Cancel. */
  pickThemes(title: string, kind: string): Promise<PickedTheme[] | null>;
  /** Asks where to save it: the path, or null for Cancel. */
  exportTheme(title: string, kind: string, name: string, text: string): Promise<string | null>;
  /** New, or in place of the one with this id. */
  saveUserTheme(id: string, side: Side, text: string): Promise<ThemesInUse>;
  deleteUserTheme(id: string): Promise<ThemesInUse>;
  /** Before it closes, SaveState asks the page (`onCloseAsked`). */
  setUnsaved(on: boolean): Promise<void>;
  onCloseAsked(listener: () => void): Promise<() => void>;
  runBackup(request: BackupRequest): Promise<JobReport>;
  previewRestore(request: RestoreRequest): Promise<RestorePreview>;
  /** The disk an xemu profile is restored into; null for the other profiles. */
  restoreDisk(profile: string): Promise<RestoreDiskView | null>;
  runRestore(request: RestoreRequest): Promise<JobReport>;
  cancelJob(): Promise<void>;
  openBackupFolder(profile: string | null): Promise<void>;
  openSaveFolder(profile: string): Promise<void>;
  pickZip(profile: string | null, title: string): Promise<string | null>;
  pickFolder(title: string, start: string | null): Promise<string | null>;
  /** The real paths of dropped files (read during the drop event). */
  droppedPaths(files: File[]): Promise<string[]>;
  identifyDrop(drop: DropArgs): Promise<DropView>;
  detectSavePaths(request: GameRequest): Promise<Detection>;
  /** "New Profile": the cleaned name, or an ErrorView saying why not. */
  checkNewProfileName(name: string): Promise<string>;
  /** Returns the id of the new (or overwritten) profile. */
  createProfile(profile: NewProfile): Promise<string>;
  /** The profiles of the emulator games picked in the game list. */
  createEmulatorProfiles(request: EmulatorProfiles): Promise<EmulatorProfilesAdded>;
  /** The saves in the chosen ROM folder (remembered when some are found). */
  emulatorRomFolder(request: RomFolderRequest): Promise<DropView>;
  /** Forgets the remembered ROM folder (only the setting): what the next drop shows. */
  forgetRomFolder(request: ForgetRomFolder): Promise<DropView>;
  /** "Find Games": the games without a profile. */
  findGames(): Promise<FoundGamesView>;
  saveList(): Promise<SaveListView | null>;
  /** Downloads the list of save folders, when there is a newer one. */
  updateSaveList(): Promise<SaveListView>;
  /** Asks the store for the unknown ones (`refresh`: all); ends when finished or stopped. */
  steamCloud(appIds: string[], refresh: boolean, onStep: (step: SteamCloudStep) => void): Promise<void>;
  stopSteamCloud(): Promise<void>;
  steamAccounts(): Promise<SteamAccountView[]>;
  /** The saves of one Steam game (`cancelJob` stops it). */
  searchSteamGame(appId: string, account: string | null): Promise<Detection>;
  minecraftWorlds(): Promise<MinecraftSourceView[]>;
  /** "Start Analysis": the results come through `onStep`. false = stopped. */
  analyzeGames(source: GameSource, games: GameToAnalyze[], onStep: (step: AnalysisStep) => void): Promise<boolean>;
  stopAnalysis(): Promise<void>;
  /** Several new profiles in one write. */
  createProfiles(batch: BatchProfiles): Promise<BatchSaved>;
  profileForEdit(profile: string): Promise<ProfileEditView>;
  /** Returns the saved name (ids of a 3.x file change at the first save). */
  updateProfile(edit: ProfileEdit): Promise<string>;
  /** Deletes profiles and groups; backups and group members stay. */
  deleteProfiles(profiles: string[]): Promise<ProfilesDeleted>;
  /** An empty text removes the note. */
  setNote(profile: string, text: string): Promise<void>;
  /** null = the values for a new group. */
  groupForEdit(group: string | null): Promise<GroupEditView>;
  /** Returns the id of the new group. */
  createGroup(group: NewGroup): Promise<string>;
  /** Returns the saved name. */
  updateGroup(edit: GroupEdit): Promise<string>;
  /** Returns the path of the shortcut on the desktop. */
  createBackupShortcut(profile: string, description: string): Promise<string>;
  playniteScript(profile: string): Promise<string>;
  /** Writes the script file and returns its path. */
  heroicScript(profile: string): Promise<string>;
  openScriptsFolder(): Promise<void>;
  pickIcon(title: string, filters: IconFilterNames): Promise<string | null>;
  /** The picked file as a picture address, before it is saved. */
  iconPreview(path: string, size: number): Promise<string>;
  /** The address of a profile's icon (`key` = `ProfileRow.icon`), for an
   *  <img>. `automatic` = the icon it has without its custom one. */
  iconUrl(profile: string, key: string, size: number, automatic?: boolean): string;
  settingsForEdit(): Promise<SettingsView>;
  /** true = SaveState has to start again (portable mode, another backup folder). */
  updateSettings(edit: SettingsEdit): Promise<boolean>;
  /** Saved at once; used at the next start. */
  setLanguage(code: string): Promise<void>;
  /** Saved at once (the question of the profile editor). */
  setMinimizeToTray(on: boolean): Promise<void>;
  /** Names for "Game process:", system programs left out. */
  runningPrograms(): Promise<string[]>;
  onlineSync(): Promise<OnlineSyncView>;
  /** The forms and settings of the Cloud panel (no network). */
  cloudSetup(): Promise<CloudSetupView>;
  /** Saved at once. */
  cloudSetProvider(provider: ProviderId): Promise<void>;
  /** "Test Connection": nothing is saved. */
  cloudTest(setup: ProviderSetup): Promise<void>;
  cloudSaveSetup(setup: ProviderSetup): Promise<void>;
  cloudSaveSync(settings: CloudSyncSettings): Promise<void>;
  /** The backup folders on this computer (no network). */
  cloudLocal(): Promise<CloudLocalView>;
  /** Connects to the active provider and lists its folders. */
  cloudFolders(): Promise<CloudFolderRow[]>;
  cloudStorage(): Promise<CloudStorageView>;
  /** Progress comes as `ServiceEvent`; `cancelJob` stops it. */
  cloudSync(direction: CloudDirection, folders: string[]): Promise<CloudSyncView>;
  cloudDelete(folders: string[]): Promise<CloudDeleteView>;
  cloudAutoLink(folders: string[]): Promise<CloudAutoLinkView>;
  cloudLinkInfo(folder: string): Promise<CloudLinkInfo>;
  cloudLink(link: CloudLinkRequest): Promise<void>;
  /** The games of RomM that look like `text`. */
  rommGames(text: string): Promise<RommGamesView>;
  /** null: no link, or its game is not in RomM any more. */
  rommLinkedGame(folder: string): Promise<RommGameRow | null>;
  /** `game` null takes the link away. */
  rommLink(folder: string, game: number | null): Promise<void>;
  rommPlatforms(): Promise<RommPlatformRow[]>;
  /** Puts a placeholder file in the library; `platform` null = a new Windows console. */
  rommCreateGame(name: string, platform: number | null): Promise<RommNewGameView>;
  /** null until RomM has scanned the file. */
  rommNewGame(platform: number, file: string): Promise<RommGameRow | null>;
  /** Opens the browser and waits for it; `cancelJob` stops the wait. */
  cloudGoogleLogin(pages: LoginPages): Promise<void>;
  /** The address the browser ended on when it could not reach SaveState. */
  cloudGooglePaste(address: string): Promise<void>;
  /** false = there was no sign-in to forget. */
  cloudGoogleLogout(): Promise<boolean>;
  /** The Google sign-in page is ready. */
  onGoogleSignIn(listener: (address: GoogleAddress) => void): Promise<() => void>;
  pickFile(title: string): Promise<string | null>;
  autostartState(): Promise<AutostartState>;
  /** Changes the real entry of the system; returns what it is now. */
  setAutostart(on: boolean): Promise<AutostartView>;
  autoBackupState(): Promise<RunnerState>;
  /** The words of the tray menu, in the language of the page. */
  setTrayWords(show: string, exit: string): Promise<void>;
  showToast(content: ToastArgs): Promise<void>;
  onEvent(listener: (event: ServiceEvent) => void): Promise<() => void>;
  onAutoBackup(listener: (event: SchedulerEvent) => void): Promise<() => void>;
  onAutoBackupState(listener: (state: RunnerState) => void): Promise<() => void>;
  /** The X hid the window: SaveState is still open in the tray. */
  onHiddenToTray(listener: (why: BackgroundView) => void): Promise<() => void>;
  /** A `--backup` run (desktop shortcut, launcher script) ended. */
  onShortcutBackup(listener: (result: ShortcutBackupView) => void): Promise<() => void>;
  /** The questions before the Home; `problemsSeen` = go on with the broken files. */
  startup(problemsSeen: boolean): Promise<StartupView>;
  /** The page asks `startup` again after it. */
  answerStartup(answer: StartupAnswer): Promise<void>;
  /** "Existing configuration found!" in this backup folder. */
  hasConfiguration(folder: string): Promise<boolean>;
  /** Nothing left to ask: automatic backup and the check for updates start. */
  startupDone(): Promise<void>;
  /** Ends SaveState (`close` may only hide it). */
  quit(): Promise<void>;
  /** Starts SaveState again; an error leaves this one as it is. */
  restart(): Promise<void>;
  /** Moves the configuration; `restart` follows. */
  switchPortable(on: boolean): Promise<void>;
  updateState(): Promise<UpdateState>;
  onUpdateState(listener: (state: UpdateState) => void): Promise<() => void>;
  /** The results of these come through `onUpdateState`. */
  checkForUpdate(): Promise<void>;
  downloadUpdate(): Promise<void>;
  cancelUpdate(): Promise<void>;
  /** `busy` = a backup, restore or transfer runs: nothing changed. */
  installUpdate(): Promise<void>;
  skipUpdate(skip: boolean): Promise<void>;
  /** A backup, a restore or a transfer runs now. */
  isBusy(): Promise<boolean>;
  /** Only `https`, in the browser. */
  openWebPage(url: string): Promise<void>;
  /** The lines after this number (0 = all in memory). */
  logLines(after: number): Promise<LogView>;
  logMessage(level: LogLevel, text: string): Promise<void>;
  /** The folder of the log files, in the file manager. */
  openLogFolder(): Promise<void>;
  /** A phase of the start that only the page can see: its time goes to the log. */
  startPhase(what: string): Promise<void>;
  setDeveloperMode(on: boolean): Promise<void>;
  /** The controller settings, and whether one is connected. */
  controllerState(): Promise<ControllerState>;
  saveControllerSettings(settings: ControllerSettings): Promise<void>;
  /** What the user does with the controller; nothing while the support is off. */
  onController(listener: (event: ControllerEvent) => void): Promise<() => void>;
  /** Brings the window to the front: a shortcut needs an answer. */
  showWindow(): Promise<void>;
  minimize(): Promise<void>;
  close(): Promise<void>;
  startDragging(): Promise<void>;
  startResizing(): Promise<void>;
}

/** WebView2 adds `window.chrome.webview` on Windows (only what we use). */
interface WebView2Bridge {
  postMessageWithAdditionalObjects?(message: string, objects: ArrayLike<unknown>): void;
}

let nextDrop = 1;

/**
 * Windows: WebView2 gives the page File objects without paths. They go to
 * Rust (src/webview2_files.rs), which answers with the paths. Elsewhere
 * (Linux) the paths come as file:// lines of text/uri-list instead.
 */
async function webview2Paths(files: File[]): Promise<string[]> {
  const bridge = (window as unknown as { chrome?: { webview?: WebView2Bridge } }).chrome?.webview;
  if (!bridge?.postMessageWithAdditionalObjects || files.length === 0) return [];
  const { listen } = await import("@tauri-apps/api/event");
  const dropId = String(nextDrop++);
  type Answer = { dropId: string; paths: string[]; error: string | null };
  let stop: (() => void) | undefined;
  const answer = new Promise<Answer>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("no paths from WebView2")), 10_000);
    void listen<Answer>("webview2-paths", (event) => {
      if (event.payload.dropId !== dropId) return;
      clearTimeout(timer);
      resolve(event.payload);
    }).then((unlisten) => {
      stop = unlisten;
      bridge.postMessageWithAdditionalObjects?.(`savestate-drop:${dropId}`, files);
    });
  });
  try {
    const result = await answer;
    if (result.error) throw new Error(result.error);
    return result.paths;
  } finally {
    stop?.();
  }
}

export function insideTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function tauriService(): Promise<Service> {
  const { Channel, convertFileSrc, invoke } = await import("@tauri-apps/api/core");
  const { listen } = await import("@tauri-apps/api/event");
  const { getCurrentWindow } = await import("@tauri-apps/api/window");

  // Errors from the commands are ErrorView objects; anything else is wrapped.
  const call = async <T>(command: string, args?: Record<string, unknown>): Promise<T> => {
    try {
      return await invoke<T>(command, args);
    } catch (error) {
      throw asErrorView(error);
    }
  };
  // A Tauri channel: the steps of a long search, in order.
  const steps = <T>(listener: (step: T) => void) => {
    const channel = new Channel<T>();
    channel.onmessage = listener;
    return channel;
  };
  const window = getCurrentWindow();

  return {
    real: true,
    windowReady: (asks) => call("window_ready", { asks }),
    appInfo: () => call("app_info"),
    listProfiles: (withoutBackups = false) => call("list_profiles", { withoutBackups }),
    listBackups: (profile) => call("list_backups", { profile }),
    setFavorite: (profile, favorite) => call("set_favorite", { profile, favorite }),
    setLock: (profile, archive) => call("set_lock", { profile, archive }),
    deleteBackups: (profile, archives) => call("delete_backups", { profile, archives }),
    setTheme: (side, id) => call("set_theme", { theme: side, id: id ?? null }),
    userThemes: () => call("user_themes"),
    pickThemes: (title, kind) => call("pick_themes", { title, kind }),
    exportTheme: (title, kind, name, text) => call("export_theme", { title, kind, name, text }),
    saveUserTheme: (id, side, text) => call("save_user_theme", { id, side, text }),
    deleteUserTheme: (id) => call("delete_user_theme", { id }),
    setUnsaved: (on) => call("set_unsaved", { on }),
    onCloseAsked: (listener) => listen("close-asked", () => listener()),
    runBackup: (request) => call("run_backup", { request }),
    previewRestore: (request) => call("preview_restore", { request }),
    restoreDisk: (profile) => call("restore_disk", { profile }),
    runRestore: (request) => call("run_restore", { request }),
    cancelJob: () => call("cancel_job"),
    openBackupFolder: (profile) => call("open_backup_folder", { profile }),
    openSaveFolder: (profile) => call("open_save_folder", { profile }),
    pickZip: (profile, title) => call("pick_zip", { profile, title }),
    pickFolder: (title, start) => call("pick_folder", { title, start }),
    droppedPaths: (files) => webview2Paths(files),
    identifyDrop: (drop) => call("identify_drop", { drop }),
    detectSavePaths: (request) => call("detect_save_paths", { request }),
    checkNewProfileName: (name) => call("check_new_profile_name", { name }),
    createProfile: (profile) => call("create_profile", { profile }),
    createEmulatorProfiles: (request) => call("create_emulator_profiles", { request }),
    emulatorRomFolder: (request) => call("emulator_rom_folder", { request }),
    forgetRomFolder: (request) => call("forget_rom_folder", { request }),
    findGames: () => call("find_games"),
    saveList: () => call("save_list"),
    updateSaveList: () => call("update_save_list"),
    steamCloud: (appIds, refresh, onStep) => call("steam_cloud", { appIds, refresh, onStep: steps(onStep) }),
    stopSteamCloud: () => call("stop_steam_cloud"),
    steamAccounts: () => call("steam_accounts"),
    searchSteamGame: (appId, account) => call("search_steam_game", { appId, account }),
    minecraftWorlds: () => call("minecraft_worlds"),
    analyzeGames: (source, games, onStep) => call("analyze_games", { source, games, onStep: steps(onStep) }),
    stopAnalysis: () => call("stop_analysis"),
    createProfiles: (batch) => call("create_profiles", { batch }),
    profileForEdit: (profile) => call("profile_for_edit", { profile }),
    updateProfile: (edit) => call("update_profile", { edit }),
    deleteProfiles: (profiles) => call("delete_profiles", { profiles }),
    setNote: (profile, text) => call("set_note", { profile, text }),
    groupForEdit: (group) => call("group_for_edit", { group }),
    createGroup: (group) => call("create_group", { group }),
    updateGroup: (edit) => call("update_group", { edit }),
    createBackupShortcut: (profile, description) => call("create_backup_shortcut", { profile, description }),
    playniteScript: (profile) => call("playnite_script", { profile }),
    heroicScript: (profile) => call("heroic_script", { profile }),
    openScriptsFolder: () => call("open_scripts_folder"),
    pickIcon: (title, filters) => call("pick_icon", { title, filters }),
    iconPreview: async (path, size) => {
      const png = new Uint8Array(await call<ArrayBuffer>("icon_preview", { path, size }));
      return `data:image/png;base64,${btoa(Array.from(png, (byte) => String.fromCharCode(byte)).join(""))}`;
    },
    // Real pixels: a sharp icon also at 125% or 200%.
    iconUrl: (profile, key, size, automatic) =>
      `${convertFileSrc(profile, "icon")}?size=${Math.ceil(size * devicePixelRatio)}&v=${key}${automatic ? "&automatic" : ""}`,
    settingsForEdit: () => call("settings_for_edit"),
    updateSettings: (edit) => call("update_settings", { edit }),
    setLanguage: (code) => call("set_language", { code }),
    setMinimizeToTray: (on) => call("set_minimize_to_tray", { on }),
    runningPrograms: () => call("running_programs"),
    onlineSync: () => call("online_sync"),
    cloudSetup: () => call("cloud_setup"),
    cloudSetProvider: (provider) => call("cloud_set_provider", { provider }),
    cloudTest: (setup) => call("cloud_test", { setup }),
    cloudSaveSetup: (setup) => call("cloud_save_setup", { setup }),
    cloudSaveSync: (settings) => call("cloud_save_sync", { settings }),
    cloudLocal: () => call("cloud_local"),
    cloudFolders: () => call("cloud_folders"),
    cloudStorage: () => call("cloud_storage"),
    cloudSync: (direction, folders) => call("cloud_sync", { direction, folders }),
    cloudDelete: (folders) => call("cloud_delete", { folders }),
    cloudAutoLink: (folders) => call("cloud_auto_link", { folders }),
    cloudLinkInfo: (folder) => call("cloud_link_info", { folder }),
    cloudLink: (link) => call("cloud_link", { link }),
    rommGames: (text) => call("romm_games", { text }),
    rommLinkedGame: (folder) => call("romm_linked_game", { folder }),
    rommLink: (folder, game) => call("romm_link", { folder, game }),
    rommPlatforms: () => call("romm_platforms"),
    rommCreateGame: (name, platform) => call("romm_create_game", { name, platform }),
    rommNewGame: (platform, file) => call("romm_new_game", { platform, file }),
    cloudGoogleLogin: (pages) => call("cloud_google_login", { pages }),
    cloudGooglePaste: (address) => call("cloud_google_paste", { address }),
    cloudGoogleLogout: () => call("cloud_google_logout"),
    onGoogleSignIn: (listener) => listen<GoogleAddress>("google-sign-in", (event) => listener(event.payload)),
    pickFile: (title) => call("pick_file", { title }),
    autostartState: () => call("autostart_state"),
    setAutostart: (on) => call("set_autostart", { on }),
    autoBackupState: () => call("auto_backup_state"),
    setTrayWords: (show, exit) => call("set_tray_words", { show, exit }),
    showToast: (content) => call("show_toast", { content }),
    onEvent: (listener) => listen<ServiceEvent>("service-event", (event) => listener(event.payload)),
    onAutoBackup: (listener) => listen<SchedulerEvent>("auto-backup", (event) => listener(event.payload)),
    onAutoBackupState: (listener) => listen<RunnerState>("auto-backup-state", (event) => listener(event.payload)),
    onHiddenToTray: (listener) => listen<BackgroundView>("hidden-to-tray", (event) => listener(event.payload)),
    onShortcutBackup: (listener) =>
      listen<ShortcutBackupView>("shortcut-backup-finished", (event) => listener(event.payload)),
    startup: (problemsSeen) => call("startup_state", { problemsSeen }),
    answerStartup: (answer) => call("startup_answer", { answer }),
    hasConfiguration: (folder) => call("has_configuration", { folder }),
    startupDone: () => call("startup_done"),
    quit: () => call("quit_app"),
    restart: () => call("restart_app"),
    switchPortable: (on) => call("switch_portable", { on }),
    updateState: () => call("update_state"),
    onUpdateState: (listener) => listen<UpdateState>("update-state", (event) => listener(event.payload)),
    checkForUpdate: () => call("update_check"),
    downloadUpdate: () => call("update_download"),
    cancelUpdate: () => call("update_cancel"),
    installUpdate: () => call("update_install"),
    isBusy: () => call("is_busy"),
    skipUpdate: (skip) => call("update_skip", { skip }),
    openWebPage: (url) => call("open_web_page", { url }),
    logLines: (after) => call("log_lines", { after }),
    logMessage: (level, text) => call("log_message", { level, text }),
    openLogFolder: () => call("open_log_folder"),
    startPhase: (what) => call("start_phase", { what }),
    setDeveloperMode: (on) => call("set_developer_mode", { on }),
    controllerState: () => call("controller_state"),
    saveControllerSettings: (settings) => call("save_controller_settings", { settings }),
    onController: (listener) => listen<ControllerEvent>("controller", (event) => listener(event.payload)),
    showWindow: () => call("show_window"),
    minimize: () => window.minimize(),
    close: () => window.close(),
    startDragging: () => window.startDragging(),
    startResizing: () => window.startResizeDragging("SouthEast"),
  };
}

let current: Promise<Service> | null = null;

/** The service for this page (created once). */
export function getService(): Promise<Service> {
  if (!current) {
    current = insideTauri() ? tauriService() : import("./mock").then((mock) => mock.mockService());
  }
  return current;
}
