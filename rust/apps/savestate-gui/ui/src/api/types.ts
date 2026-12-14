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

export type JobKind = "backup" | "restore";

export type ServiceEvent =
  | { type: "jobStarted"; kind: JobKind; profiles: number; bytes: number }
  | { type: "jobProgress"; kind: JobKind; done: number; total: number }
  | { type: "profileFinished"; kind: JobKind; profile: string; ok: boolean }
  | { type: "jobFinished"; kind: JobKind };

export interface ToastContent {
  kind: "success" | "error";
  title: string;
  message: string;
  theme: Theme;
}

/** An answer that is not an ErrorView (a broken bridge, a bug) becomes one. */
export function asErrorView(error: unknown): ErrorView {
  if (error && typeof error === "object" && "code" in error && "message" in error) {
    const view = error as Partial<ErrorView>;
    return { code: String(view.code), message: String(view.message), details: view.details ?? [] };
  }
  return { code: "internal", message: String(error), details: [] };
}
