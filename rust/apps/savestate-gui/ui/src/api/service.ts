// service.ts — the only way the page talks to SaveState. In the app every
// call goes to a Tauri command (src/commands.rs), which calls ss-service.
// Opened in a plain browser (pnpm dev, no Tauri) the calls go to mock.ts,
// so the look can be checked without touching any real file.

import type {
  AppInfo,
  BackupRequest,
  BackupRow,
  DeleteReport,
  JobReport,
  ProfileRow,
  RestorePreview,
  RestoreRequest,
  ServiceEvent,
  ToastContent,
} from "./types";
import { asErrorView } from "./types";

export interface Service {
  /** True when the calls reach the real service (inside the app). */
  readonly real: boolean;
  windowReady(): Promise<number>;
  appInfo(): Promise<AppInfo>;
  listProfiles(): Promise<ProfileRow[]>;
  listBackups(profile: string): Promise<BackupRow[]>;
  setFavorite(profile: string, favorite: boolean): Promise<void>;
  setLock(profile: string, archive: string | null): Promise<void>;
  deleteBackups(profile: string, archives: string[]): Promise<DeleteReport>;
  setTheme(theme: string): Promise<void>;
  runBackup(request: BackupRequest): Promise<JobReport>;
  previewRestore(request: RestoreRequest): Promise<RestorePreview>;
  runRestore(request: RestoreRequest): Promise<JobReport>;
  cancelJob(): Promise<void>;
  openBackupFolder(profile: string | null): Promise<void>;
  openSaveFolder(profile: string): Promise<void>;
  pickZip(profile: string | null, title: string): Promise<string | null>;
  showToast(content: ToastContent): Promise<void>;
  /** Browser preview only: the color of the fake letter icon of a profile. */
  mockIconColor?(name: string): string | undefined;
  onEvent(listener: (event: ServiceEvent) => void): Promise<() => void>;
  minimize(): Promise<void>;
  close(): Promise<void>;
  startDragging(): Promise<void>;
  startResizing(): Promise<void>;
}

export function insideTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function tauriService(): Promise<Service> {
  const { invoke } = await import("@tauri-apps/api/core");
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
  const window = getCurrentWindow();

  return {
    real: true,
    windowReady: () => call("window_ready"),
    appInfo: () => call("app_info"),
    listProfiles: () => call("list_profiles"),
    listBackups: (profile) => call("list_backups", { profile }),
    setFavorite: (profile, favorite) => call("set_favorite", { profile, favorite }),
    setLock: (profile, archive) => call("set_lock", { profile, archive }),
    deleteBackups: (profile, archives) => call("delete_backups", { profile, archives }),
    setTheme: (theme) => call("set_theme", { theme }),
    runBackup: (request) => call("run_backup", { request }),
    previewRestore: (request) => call("preview_restore", { request }),
    runRestore: (request) => call("run_restore", { request }),
    cancelJob: () => call("cancel_job"),
    openBackupFolder: (profile) => call("open_backup_folder", { profile }),
    openSaveFolder: (profile) => call("open_save_folder", { profile }),
    pickZip: (profile, title) => call("pick_zip", { profile, title }),
    showToast: (content) => call("show_toast", { content }),
    onEvent: (listener) => listen<ServiceEvent>("service-event", (event) => listener(event.payload)),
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
