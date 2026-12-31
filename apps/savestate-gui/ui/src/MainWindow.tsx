// MainWindow.tsx — the Home (SaveState_gui.py + gui/gui_handlers.py in
// 3.x): custom title bar, Profiles table, Actions, General, Cloud Sync, log
// button and status bar, at the 3.4 sizes (08-ui-ux.md §3). Features not
// ported yet keep their place, disabled, with a tooltip saying so.

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Service } from "./api/service";
import type {
  AppInfo,
  ConfigProblem,
  ControllerSettings,
  ControllerShortcut,
  DropArgs,
  JobReport,
  ProfileOutcome,
  ProfileRow,
  RunnerState,
  ServiceEvent,
  SettingsView,
  UpdateState,
} from "./api/types";
import { asErrorView } from "./api/types";
import { cloudError } from "./cloud_utils/cloudMessages";
import { CloudPanel } from "./cloud_utils/CloudPanel";
import { useCloud } from "./cloud_utils/useCloud";
import type { FirstList } from "./common/firstDrawing";
import { errorBox, errorHtml, errorLine, errorShort, leftOutBox, noteText, outcomesBox } from "./common/errors";
import { baseName, escapeHtml, formatDateTime } from "./common/format";
import { tr } from "./common/i18n";
import { backupProblem, skippedTexts } from "./common/notices";
import { notesKey, problemText } from "./common/startup";
import { choiceOf, DARK, LIGHT, showTheme, type ThemeChoice, themeName, themeOf, useShownTheme, useUserThemes } from "./common/theme";
import type { Theme } from "./common/themeFile";
import { padFocus } from "./controller/focus";
import { PROFILE_ACTIONS } from "./controller/model";
import { logLine, oneLine } from "./common/log";
import { deleteOrCancel, type MessageOptions, useMessageBox, yesNo } from "./dialogs/Dialog";
import { GroupDialog, GroupMemberSelectionDialog } from "./dialogs/GroupDialog";
import { ScriptDialog } from "./dialogs/ScriptDialog";
import { SettingsPanel } from "./dialogs/SettingsDialog";
import { ManageBackupsDialog } from "./dialogs/ManageBackupsDialog";
import { RestoreDialog } from "./dialogs/RestoreDialog";
import { UpdateDialog } from "./dialogs/UpdateDialog";
import { BusyIndicator } from "./gui_components/BusyIndicator";
import { CenteredIconButton } from "./gui_components/CenteredIconButton";
import { ConsoleLog, LogButton } from "./gui_components/ConsoleLog";
import { ControllerPanel, MIN_PROFILES_FOR_ALL } from "./gui_components/ControllerPanel";
import { DragDropOverlay } from "./gui_components/DragDropHandler";
import { type DropDeps, handleDrop, handleNewProfile, handleFindGames } from "./gui_components/ProfileCreationManager";
import { EmptyStateWidget } from "./gui_components/EmptyStateWidget";
import { type MenuActions, ProfileContextMenu } from "./gui_components/ProfileContextMenu";
import { NOTE_HIDE_DELAY, type NoteAnchor, NotePopupWidget } from "./gui_components/NotePopupWidget";
import { ProfileEditor } from "./gui_components/ProfileEditor";
import { RowIcon } from "./gui_components/ProfileIcon";
import { NO_SELECTION, ProfileListManager, type Selection, visibleSelection } from "./gui_components/ProfileListManager";
import { useSearch } from "./gui_components/SearchOverlay";
import { ThemeNotice } from "./gui_components/ThemeNotice";
import { UpdateIndicator } from "./gui_components/UpdateIndicator";
import { useProfileSearch } from "./gui_components/useProfileSearch";
import {
  CloseGlyph,
  Icon,
  ManageBackupsIcon,
  MinimizeGlyph,
  MinusGlyph,
  PlusGlyph,
} from "./gui_components/svg_icons";

/** How long the note "still open in the tray" stays (3.x balloon: 2-3 s). */
const HIDDEN_HINT_MS = 3000;
/** A passing message in the status bar, over one that must stay. */
const STATUS_OVER_NOTICE_MS = 8000;
/** "Backup Selected": longer texts get smaller letters, to leave room for the "+". */
const LONG_BACKUP_TEXT = 15;

/** 3.x connects half a second after the window is up. */
const CLOUD_CONNECT_DELAY_MS = 500;

type Modal =
  | { kind: "restore"; profile: ProfileRow }
  | { kind: "group"; profile: ProfileRow }
  | { kind: "manage"; profile: ProfileRow }
  | { kind: "element"; element: ReactNode }
  | null;

/** What replaces the profile list (3.x shows one inline panel at a time). */
type Panel =
  | { kind: "edit"; id: string }
  | { kind: "settings" }
  | { kind: "controller" }
  /** `settings`: the gear shows the cloud settings in the Cloud panel. */
  | { kind: "cloud"; settings: boolean }
  /** A step of a longer job (the list of games to add): only its own buttons close it. */
  | { kind: "step"; name: string; element: ReactNode }
  | null;

interface Job {
  kind: "backup" | "restore";
  label: string;
  percent: number;
}

interface Props {
  service: Service;
  info: AppInfo;
  /** The rows the Home is drawn with the first time. */
  firstList: FirstList;
  /** Small problems of the configuration, told once. */
  notes?: ConfigProblem[];
}

/** localStorage: the small problems already told (`notesKey`). */
const NOTES_TOLD = "savestate.configurationNotes";

/** "• name (12/12/2026 09:20)" in the question before a restore of several. */
function batchLine(row: ProfileRow | undefined, name: string): string {
  const date = row?.lastBackup ? formatDateTime(row.lastBackup) : tr("Unknown");
  return `• ${escapeHtml(name)} (${date})`;
}

/** What a finished job left undone, after the words of the status line. */
function withNotes(status: string, outcomes: ProfileOutcome[]): string {
  return [status, ...outcomes.flatMap((outcome) => outcome.notes.map(noteText))].join(" ");
}

export function MainWindow({ service, info, firstList, notes }: Props) {
  const [themes, setThemes] = useState<ThemeChoice>(() => choiceOf(info));
  /** The theme being tried in the settings, not saved yet. */
  const [triedTheme, setTriedTheme] = useState<Theme | null>(null);
  const [themeEditor, setThemeEditor] = useState<"closed" | "open" | "look">("closed");
  const [profiles, setProfiles] = useState<ProfileRow[]>(firstList.rows);
  /** The backups of the first rows are still being counted. */
  const [counting, setCounting] = useState(firstList.counted !== null);
  /** The number of the last reading of the list: an older one that ends
   *  after it is left out. */
  const lastReading = useRef(0);
  /** Also the rows hidden by the search: the actions use `selection`. */
  const [wholeSelection, setSelection] = useState<Selection>(NO_SELECTION);
  const [backupMode, setBackupMode] = useState<"single" | "all">("single");
  const [job, setJob] = useState<Job | null>(null);
  const [status, setStatus] = useState("");
  const [runner, setRunner] = useState<RunnerState>({ state: "waiting" });
  const [modal, setModal] = useState<Modal>(null);
  const [panel, setPanel] = useState<Panel>(null);
  const [menu, setMenu] = useState<{ row: ProfileRow; x: number; y: number } | null>(null);
  const [note, setNote] = useState<{ anchor: NoteAnchor; editing: boolean } | null>(null);
  const noteTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  /** The rows of "Upload to Cloud" while it runs. */
  const [uploadingIds, setUploadingIds] = useState<string[]>([]);
  const [showIcons, setShowIcons] = useState(info.showProfileIcons);
  const [logOpen, setLogOpen] = useState(false);
  const [update, setUpdate] = useState<UpdateState>({ state: "idle", release: null });
  const [updateOpen, setUpdateOpen] = useState(false);
  const [messageBox, ask] = useMessageBox();

  // What the page did, for developer mode: the engine writes its own lines.
  const addLog = useCallback((line: string) => void service.logMessage("debug", line).catch(() => {}), [service]);

  useEffect(() => {
    let stop: (() => void) | undefined;
    let live = true;
    void service.onUpdateState(setUpdate).then(async (unlisten) => {
      if (live) stop = unlisten;
      else unlisten();
      const now = await service.updateState().catch(() => null);
      if (live && now) setUpdate(now);
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [service]);

  // Small problems of the configuration: told once, until they change.
  useEffect(() => {
    if (!notes?.length || localStorage.getItem(NOTES_TOLD) === notesKey(notes)) return;
    void ask({ title: tr("Application Settings"), text: notes.map(problemText).join("\n\n"), rich: true, icon: "warning" }).then(() =>
      localStorage.setItem(NOTES_TOLD, notesKey(notes)),
    );
  }, [notes, ask]);

  const reload = useCallback(async (reading?: Promise<ProfileRow[]>) => {
    lastReading.current += 1;
    const number = lastReading.current;
    try {
      const rows = await (reading ?? service.listProfiles());
      if (number !== lastReading.current) return;
      setProfiles(rows);
      setCounting(false);
      setSelection((current) => {
        const ids = current.ids.filter((id) => rows.some((row) => row.id === id));
        return { ids, anchor: ids.includes(current.anchor ?? "") ? current.anchor : (ids[0] ?? null) };
      });
    } catch (error) {
      addLog(asErrorView(error).message);
    }
  }, [service, addLog]);

  // The end of the start, in the log: the list is on screen.
  const drawn = useRef(false);
  useEffect(() => {
    if (counting || drawn.current) return;
    drawn.current = true;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => void service.startPhase("the list of the profiles is drawn, with its backups").catch(() => {})),
    );
  }, [counting, service]);

  // Which screen the user is in, and the text of the status line.
  const edited = panel?.kind === "edit" ? profiles.find((row) => row.id === panel.id)?.name : undefined;
  const screen =
    panel === null
      ? "profile list"
      : panel.kind === "edit"
        ? `editor of '${edited ?? "a profile"}'`
        : panel.kind === "cloud" && panel.settings
          ? "cloud settings"
          : panel.kind === "step"
            ? panel.name
            : panel.kind;
  const lastScreen = useRef("profile list");
  useEffect(() => {
    if (screen === lastScreen.current) return;
    lastScreen.current = screen;
    logLine("info", `Screen: ${screen}`);
  }, [screen]);
  useEffect(() => {
    if (status) logLine("debug", `Status line: ${oneLine(status)}`);
  }, [status]);

  // The backups of the first rows, when counting them was slow.
  useEffect(() => {
    const { counted } = firstList;
    if (counted) void Promise.resolve().then(() => reload(counted));
  }, [firstList, reload]);

  // Job progress from the service, shown in the status bar.
  useEffect(() => {
    let stop: (() => void) | undefined;
    let live = true;
    void service
      .onEvent((event: ServiceEvent) => {
        // The cloud has a bar of its own (cloud_utils/useCloud.tsx).
        if (event.type === "jobProgress" && event.kind !== "cloud" && event.total > 0) {
          const percent = Math.min(100, Math.round((event.done / event.total) * 100));
          setJob((current) => (current ? { ...current, percent } : current));
        } else if (event.type === "profileFinished") {
          addLog(`${event.kind} ${event.profile}: ${event.ok ? "ok" : "failed"}`);
        }
      })
      .then((unlisten) => {
        if (live) stop = unlisten;
        else unlisten();
      });
    return () => {
      live = false;
      stop?.();
    };
  }, [service, addLog]);

  const { overlay: searchOverlay, searching, search: runSearch } = useSearch(service);
  /** The search of the "Manage Profiles" list, which shows its own progress. */
  const [analyzing, setAnalyzing] = useState(false);

  const homeCovered = Boolean(modal || messageBox || panel || updateOpen || note?.editing || menu || searching);
  // Also during a backup: it only changes which rows are on screen.
  const { search, box: searchBox, write: writeSearch, close: closeSearch } = useProfileSearch({
    covered: homeCovered,
    hasProfiles: profiles.length > 0,
  });

  /** A dialog over the window; resolves with its answer. */
  const showDialog = useCallback(
    <T,>(make: (done: (value: T) => void) => ReactNode) =>
      new Promise<T>((resolve) =>
        setModal({
          kind: "element",
          element: make((value) => {
            setModal(null);
            resolve(value);
          }),
        }),
      ),
    [],
  );

  /** The same in place of the Home. */
  const showPage = useCallback(
    <T,>(name: string, make: (done: (value: T) => void) => ReactNode) =>
      new Promise<T>((resolve) => {
        closeSearch();
        setPanel({
          kind: "step",
          name,
          element: make((value) => {
            setPanel(null);
            resolve(value);
          }),
        });
      }),
    [closeSearch],
  );

  const cloud = useCloud({ service, ask, addLog, setStatus, reloadProfiles: () => void reload(), showDialog });

  // "Auto-connect on startup" of the active provider, quietly: a server
  // that does not answer only leaves a line in the log.
  const { loadSetup, connect: connectCloud } = cloud;
  useEffect(() => {
    const timer = setTimeout(() => {
      void loadSetup().then((setup) => (setup?.connectAtStart ? connectCloud() : null));
    }, CLOUD_CONNECT_DELAY_MS);
    return () => clearTimeout(timer);
  }, [loadSetup, connectCloud]);

  // The words of the tray menu, in the language of the page.
  useEffect(() => {
    service.setTrayWords(tr("Show SaveState"), tr("Exit")).catch((error) => addLog(`tray: ${asErrorView(error).message}`));
  }, [service, addLog]);

  // The automatic backups run in the background (src/background.rs), which
  // also shows their notifications: here the list and the log follow.
  useEffect(() => {
    const stops: (() => void)[] = [];
    let live = true;
    const follow = (listening: Promise<() => void>) => {
      void listening.then((stop) => (live ? stops.push(stop) : stop()));
    };
    follow(
      service.onAutoBackup((event) => {
        if (event.type === "backupDone") {
          addLog(`automatic backup ${event.profile}: ${baseName(event.archive)}`);
          void reload();
        } else if (event.type === "backupNotDone") {
          addLog(`automatic backup ${event.profile}: ${event.message}`);
        } else if (event.type === "savesMissing") {
          for (const { profile, paths } of event.profiles) addLog(`automatic backup ${profile}: not found: ${paths.join(", ")}`);
        } else if (event.type === "uploadNotDone") {
          addLog(`upload ${event.folders.join(", ")}: ${event.message}`);
        } else if (event.type === "syncDone") {
          addLog(`${event.kind} cloud sync: ${event.uploaded} uploaded`);
        } else if (event.type === "syncNotDone") {
          addLog(`${event.kind} cloud sync: ${event.message}`);
        } else if (event.type === "processListFailed") {
          addLog(`programs: ${event.message}`);
        }
      }),
    );
    follow(service.onAutoBackupState(setRunner));
    service.autoBackupState().then(
      (state) => live && setRunner(state),
      (error) => addLog(`automatic backup: ${asErrorView(error).message}`),
    );
    follow(
      service.onShortcutBackup((result) => {
        addLog(`shortcut backup ${result.requested}: ${result.ok ? "ok" : "failed"}`);
        void reload();
      }),
    );
    follow(
      service.onHiddenToTray((why) => {
        const title = why.periodicSync
          ? tr("Running in background for periodic sync.")
          : why.autoBackup.length > 0
            ? tr("Running in background for automatic backups.")
            : tr("Minimized to system tray.");
        service
          .showToast({ title, message: "", durationMs: HIDDEN_HINT_MS })
          .catch((error) => addLog(`toast: ${asErrorView(error).message}`));
      }),
    );
    return () => {
      live = false;
      for (const stop of stops) stop();
    };
  }, [service, addLog, reload]);

  const visibleRows = useMemo(() => {
    const term = (search ?? "").trim().toLowerCase();
    return term ? profiles.filter((row) => row.name.toLowerCase().includes(term)) : profiles;
  }, [profiles, search]);

  const selection = useMemo(() => visibleSelection(visibleRows, wholeSelection), [visibleRows, wholeSelection]);
  const selectedRows = visibleRows.filter((row) => selection.ids.includes(row.id));
  const current = visibleRows.find((row) => row.id === selection.anchor) ?? selectedRows[0];
  const hasSelection = selectedRows.length > 0;
  const hasProfiles = profiles.length > 0;
  const busy = job !== null;
  /** An upload, download or deletion in the cloud: one job at a time. */
  const cloudBusy = cloud.transfer !== null;

  const iconFor = (row: ProfileRow): ReactNode => <RowIcon service={service} row={row} size={16} show={showIcons} />;

  const showError = (title: string, error: unknown) => {
    const view = asErrorView(error);
    addLog(`${title}: ${view.message}`);
    return ask({ title, text: errorBox(view), rich: true, icon: "critical" });
  };

  const toast = (ok: boolean, title: string, message: string, row?: ProfileRow) => {
    const game = row?.icon && !row.isGroup ? { id: row.id, icon: row.icon } : undefined;
    service.showToast({ ok, title, message, game }).catch((error) => {
      addLog(`toast: ${asErrorView(error).message}`);
    });
  };

  // ---- Theme -----------------------------------------------------------
  // Startup.tsx drew the first one: here only what changes it. `ofUser`: the
  // file of the one in use can be written again.
  const ofUser = useUserThemes();
  const theme = useMemo(() => triedTheme ?? themeOf(themes, ofUser), [triedTheme, themes, ofUser]);
  const drawnTheme = useRef(theme);
  useLayoutEffect(() => {
    if (drawnTheme.current === theme) return;
    drawnTheme.current = theme;
    showTheme(theme);
  }, [theme]);

  /** Also the one being made in the editor. */
  const shownTheme = useShownTheme();

  /** The sun and the moon: the other side, with the theme chosen for it. */
  const toggleTheme = () => {
    const side = theme.base === "dark" ? "light" : "dark";
    setTriedTheme(null);
    setThemes({ ...themes, side });
    service.setTheme(side).catch((error) => addLog(`theme: ${asErrorView(error).message}`));
  };

  /** "Save" of the settings: this theme, on its side. */
  const saveTheme = async (chosen: Theme) => {
    await service.setTheme(chosen.base, chosen.id);
    setThemes((before) => ({ ...before, side: chosen.base, [chosen.base]: chosen.id }));
  };

  /** From a theme that cannot be read: the saved one, or the plain one of
   *  the side when it is the saved one that cannot. */
  const leaveTheme = () => {
    if (triedTheme) {
      setTriedTheme(null);
      return;
    }
    saveTheme(theme.base === "dark" ? DARK : LIGHT).catch((error) => addLog(`theme: ${asErrorView(error).message}`));
  };

  // ---- Backup ------------------------------------------------------------
  const runBackup = async (ids: string[], all: boolean, label: string) => {
    setJob({ kind: "backup", label, percent: 0 });
    setStatus(label);
    try {
      return await service.runBackup({ profiles: ids, all });
    } finally {
      setJob(null);
      void reload();
    }
  };

  /** A backup without some of the saves is told in a box, also when the rest went well. */
  const tellLeftOut = async (outcomes: ProfileOutcome[], quiet: boolean) => {
    const text = quiet ? null : leftOutBox(outcomes);
    if (text) await ask({ title: tr("Backup Completed with Issues"), text, rich: true, icon: "warning" });
  };

  // What went well is in the status line and in the notification; a box
  // only for what did not.
  const reportBatch = async (report: JobReport, allMode: boolean, quiet: boolean) => {
    const done = report.results.filter((outcome) => outcome.status === "done");
    const failed = report.results.filter((outcome) => outcome.status === "failed");
    const skipped = report.results.filter((outcome) => outcome.status === "skipped");
    if (report.cancelled) {
      setStatus(tr("Backup cancelled: {0} profile(s) backed up before cancellation.", done.length));
      toast(false, tr("Backup Cancelled"), tr("Backup cancelled.\n✓ {0} completed before cancellation.", done.length));
      return;
    }
    if (failed.length === 0 && skipped.length === 0) {
      setStatus(withNotes(tr("Backup completed: {0} profile(s) backed up.", done.length), done));
      toast(true, tr("Backup Complete"), tr("Backup All completed successfully.\n✓ {0} profile(s) backed up.", done.length));
      await tellLeftOut(done, quiet);
      return;
    }
    setStatus(tr("Backup: {0} succeeded, {1} failed, {2} skipped.", done.length, failed.length, skipped.length));
    toast(false, tr("Backup Error"), tr("Backup All: {0} succeeded, {1} failed.", done.length, failed.length + skipped.length));
    if (quiet) return;
    const problems = [...failed, ...skipped];
    const parts = [tr("<b>Profiles not backed up: {0}.</b> Backed up: {1}.", problems.length, done.length), outcomesBox(problems)];
    const leftOut = leftOutBox(done);
    if (leftOut) parts.push(leftOut);
    await ask({
      title: tr(allMode ? "Backup All Completed with Issues" : "Backup Completed with Issues"),
      text: parts.join("<br><br>"),
      rich: true,
      icon: "warning",
    });
  };

  /** `quiet`: a shortcut while another program is in front. The result is
   *  a notification; no question and no message waits in the window. */
  const backupAll = async (quiet = false) => {
    try {
      if (!quiet) {
        const answer = await ask({
          title: tr("Backup All Profiles"),
          text: tr("<b>Back up all {0} profiles?</b>", profiles.length),
          rich: true,
          icon: "question",
          buttons: yesNo(true),
        });
        if (answer !== "yes") return;
      }
      const report = await runBackup([], true, tr("Starting backup for all {0} profiles...", profiles.length));
      await reportBatch(report, true, quiet);
    } catch (error) {
      await backupFailed(error, quiet);
    }
  };

  const backupFailed = async (error: unknown, quiet: boolean) => {
    setStatus(tr("Backup Error"));
    toast(false, tr("Backup Error"), errorLine(asErrorView(error)));
    if (!quiet) await showError(tr("Operation Error"), error);
  };

  const backupRows = async (rows: ProfileRow[], quiet = false) => {
    try {
      if (rows.length > 1) {
        const report = await runBackup(
          rows.map((row) => row.id),
          false,
          tr("Backing up {0} selected profiles...", rows.length),
        );
        await reportBatch(report, false, quiet);
        return;
      }
      const [row] = rows;
      if (!row) return;
      const report = await runBackup([row.id], false, tr("Starting backup for '{0}'...", row.name));
      const problems = report.results.filter((outcome) => outcome.status !== "done");
      if (report.cancelled) {
        setStatus(tr("Backup cancelled: {0} profile(s) backed up before cancellation.", 0));
      } else if (problems.length === 0) {
        setStatus(withNotes(tr("Backup completed: {0} profile(s) backed up.", report.results.length), report.results));
        const archives = report.results.map((outcome) => baseName(outcome.archive ?? outcome.profile));
        addLog(`backup: ${archives.join(", ")}`);
        toast(true, tr("Backup Complete"), tr("Backup completed successfully:\n'{0}'", row.name), row);
        await tellLeftOut(report.results, quiet);
      } else {
        const [problem] = problems;
        setStatus(`${problem.profile}: ${errorShort(problem)}`);
        toast(false, tr("Backup Error"), backupProblem(problem.profile, problem), row);
        if (!quiet) await ask({ title: tr("Backup Error"), text: outcomesBox(problems), rich: true, icon: "critical" });
      }
    } catch (error) {
      await backupFailed(error, quiet);
    }
  };

  const onBackup = async () => {
    if (busy) await service.cancelJob();
    else if (backupMode === "all") await backupAll();
    else await backupRows(selectedRows);
  };

  // ---- Restore -----------------------------------------------------------
  const runRestore = async (request: Parameters<Service["runRestore"]>[0], label: string) => {
    setJob({ kind: "restore", label, percent: 0 });
    setStatus(label);
    try {
      const report = await service.runRestore(request);
      const problems = report.results.filter((outcome) => outcome.status !== "done");
      if (report.cancelled) {
        setStatus(tr("Restore cancelled."));
      } else if (problems.length === 0) {
        setStatus(withNotes(tr("Restore completed successfully."), report.results));
      } else {
        setStatus(tr("Restore failed."));
        await ask({ title: tr("Restore Failed"), text: outcomesBox(problems), rich: true, icon: "critical" });
      }
    } catch (error) {
      setStatus(tr("Restore failed."));
      await showError(tr("Restore Failed"), error);
    } finally {
      setJob(null);
      void reload();
    }
  };

  const restoreArchive = async (profile: ProfileRow, archive: string) => {
    try {
      const preview = await service.previewRestore({ kind: "archive", profile: profile.id, archive });
      const plan = preview.restores[0];
      if (!plan) {
        for (const outcome of preview.skipped) addLog(`${outcome.profile}: ${outcome.message ?? outcome.code}`);
        const text = preview.skipped.length > 0 ? outcomesBox(preview.skipped) : errorHtml({ code: "noBackup" });
        await ask({ title: tr("Restore Failed"), text, rich: true, icon: "critical" });
        return;
      }
      const list = (replaced: boolean) =>
        plan.targets
          .filter((target) => target.replaced === replaced)
          .map((target) => `• ${escapeHtml(target.destination)}`)
          .join("<br>");
      // A path that joined the profile after this backup (a second memory
      // card), or a folder that was empty then.
      const untouched = list(false);
      const answer = await ask({
        title: tr("Confirm Final Restore"),
        text: tr(
          "<b>Replace the current saves with the backup '{0}'?</b><br><br>They are here:<br>{1}",
          escapeHtml(baseName(archive)),
          untouched ? `${list(true)}<br><br>${tr("Not in this backup, left as they are:")}<br>${untouched}` : list(true),
        ),
        rich: true,
        icon: "warning",
        buttons: yesNo(false),
      });
      if (answer !== "yes") {
        setStatus(tr("Restore cancelled."));
        return;
      }
      await runRestore({ kind: "archive", profile: profile.id, archive }, tr("Starting restore for '{0}'...", profile.name));
    } catch (error) {
      await showError(tr("Restore Failed"), error);
    }
  };

  // No profile selected: the ZIP itself says where its saves go, for who
  // lost the profiles (3.x `_handle_standalone_zip_restore`).
  const restoreLooseZip = async () => {
    try {
      const archive = await service.pickZip(null, tr("Select Backup ZIP File"));
      if (!archive) return;
      const [plan] = (await service.previewRestore({ kind: "loose", archive })).restores;
      const answer = await ask({
        title: tr("Restore from ZIP"),
        text: tr(
          "<b>Replace the current saves of '{0}' with the ones in this ZIP?</b><br><br>They go here:<br>{1}<br><br>ZIP: {2}",
          escapeHtml(plan.profile),
          plan.targets.map((target) => `• ${escapeHtml(target.destination)}`).join("<br>"),
          escapeHtml(baseName(archive)),
        ),
        rich: true,
        icon: "warning",
        buttons: yesNo(false),
      });
      if (answer !== "yes") {
        setStatus(tr("Restore cancelled."));
        return;
      }
      await runRestore({ kind: "loose", archive }, tr("Starting restore for '{0}'...", plan.profile));
    } catch (error) {
      await showError(tr("Restore Failed"), error);
    }
  };

  const restoreLatest = async (ids: string[]) => {
    try {
      const preview = await service.previewRestore({ kind: "latest", profiles: ids });
      const skipped = skippedTexts(preview.skipped);
      for (const outcome of preview.skipped) {
        if (outcome.code !== "noBackup" && outcome.message) addLog(`${outcome.profile}: ${outcome.message}`);
      }
      if (preview.restores.length === 0) {
        const text = [tr("<b>No profile can be restored.</b>"), "", ...skipped.map(escapeHtml)].join("<br>");
        await ask({ title: tr("Nothing to Restore"), text, rich: true, icon: "warning" });
        return;
      }
      const lines = [
        tr("<b>Replace the current saves of these profiles with their latest backup?</b>"),
        "",
        ...preview.restores.map((plan) =>
          batchLine(
            profiles.find((row) => row.name === plan.profile),
            plan.profile,
          ),
        ),
      ];
      if (skipped.length) lines.push("", ...skipped.map(escapeHtml));
      if (preview.restores.some((plan) => plan.xemu)) lines.push("", tr("<b>Keep xemu closed while restoring.</b>"));
      const answer = await ask({ title: tr("Confirm Batch Restore"), text: lines.join("<br>"), rich: true, icon: "warning", buttons: yesNo(false) });
      if (answer !== "yes") {
        setStatus(tr("Batch restore cancelled."));
        return;
      }
      await runRestore({ kind: "latest", profiles: ids }, tr("Restoring {0} profiles...", preview.restores.length));
    } catch (error) {
      await showError(tr("Restore Failed"), error);
    }
  };

  const onRestore = () => restoreRows(selectedRows);
  const restoreRows = async (rows: ProfileRow[]) => {
    const [first] = rows;
    if (!first) {
      await restoreLooseZip();
      return;
    }
    if (rows.length > 1) {
      const groups = rows.filter((row) => row.isGroup).map((row) => row.name);
      if (groups.length) {
        await ask({
          title: tr("Groups in Selection"),
          text: tr(
            "<b>Groups are restored one at a time.</b> Select only one group, or only profiles.<br><br>Groups selected: {0}",
            escapeHtml(groups.join(", ")),
          ),
          rich: true,
          icon: "warning",
        });
        return;
      }
      await restoreLatest(rows.map((row) => row.id));
      return;
    }
    if (first.unsupported) {
      await ask({ title: tr("Restore"), text: errorHtml({ code: "handlerMissing" }), rich: true, icon: "information" });
      return;
    }
    setModal(first.isGroup ? { kind: "group", profile: first } : { kind: "restore", profile: first });
  };

  // ---- General -----------------------------------------------------------
  const openBackupFolder = async () => {
    try {
      await service.openBackupFolder(null);
    } catch (error) {
      await showError(tr("Error"), error);
    }
  };

  const openSaveFolder = async (row: ProfileRow) => {
    if (row.isGroup) {
      setStatus(tr("Right-click on '{0}' to edit group settings", row.name));
      return;
    }
    try {
      await service.openSaveFolder(row.id);
      setStatus(tr("Opened save folder for '{0}'", row.name));
    } catch {
      setStatus(tr("Save folder for '{0}' does not exist", row.name));
    }
  };

  const toggleFavorite = async (row: ProfileRow) => {
    try {
      await service.setFavorite(row.id, !row.favorite);
      await reload();
    } catch (error) {
      await showError(tr("Save Error"), error);
    }
  };

  // ---- Delete (3.x handle_delete_profile) --------------------------------
  const deleteSelected = () => deleteRows(selectedRows);
  const deleteRows = async (targets: ProfileRow[]) => {
    if (targets.length === 0) return;
    const groups = targets.filter((row) => row.isGroup).length;
    const [first] = targets;
    let title: string;
    let text: string;
    if (targets.length > 1) {
      const names = targets.slice(0, 5).map((row) => `• ${escapeHtml(row.name)}`);
      let list = names.join("<br>");
      if (targets.length > 5) list += tr("<br>• ... and {0} more", targets.length - 5);
      title = tr("Confirm Multiple Deletion");
      text = tr(
        "<b>Delete {0} profiles?</b><br><br>{1}{2}<br><br>The backups already made stay.",
        targets.length,
        list,
        groups ? `<br><br>${tr("The profiles of a group are not deleted: they go back to the list.")}` : "",
      );
    } else if (first.isGroup) {
      title = tr("Confirm Group Deletion");
      text = tr(
        "<b>Delete the group '{0}'?</b><br><br>Its profiles are not deleted: they go back to the list.",
        escapeHtml(first.name),
      );
    } else {
      title = tr("Confirm Deletion");
      text = tr(
        "<b>Delete the profile '{0}'?</b><br><br>The backups already made stay.",
        escapeHtml(first.name),
      );
    }
    const answer = await ask({ title, text, rich: true, icon: "warning", buttons: deleteOrCancel() });
    if (answer !== "yes") return;
    try {
      const result = await service.deleteProfiles(targets.map((row) => row.id));
      for (const failed of result.failed) addLog(`delete: ${failed.message}`);
      const [done] = result.deleted;
      if (targets.length > 1) {
        setStatus(
          result.failed.length
            ? tr("Deleted {0} profile(s), {1} failed.", result.deleted.length, result.failed.length)
            : tr("Deleted {0} profile(s).", result.deleted.length),
        );
      } else if (!done) {
        await showError(tr("Error"), result.failed[0]);
      } else if (done.wasGroup) {
        setStatus(tr("Group '{0}' deleted ({1} profiles now visible).", done.name, done.ungrouped.length));
      } else if (done.backupFolderRemoved) {
        setStatus(tr("Profile '{0}' deleted (empty backup folder removed).", done.name));
      } else if (done.backupsKept > 0) {
        setStatus(tr("Profile '{0}' deleted (backup files preserved).", done.name));
      } else {
        setStatus(tr("Profile '{0}' deleted.", done.name));
      }
    } catch (error) {
      await showError(tr("Error"), error);
    }
    await reload();
  };

  // ---- Notes ---------------------------------------------------------------
  const closeNote = useCallback(() => {
    clearTimeout(noteTimer.current);
    setNote(null);
  }, []);
  const noteAnchor = (row: ProfileRow, place: { left: number; top: number; bottom: number }): NoteAnchor => ({
    id: row.id,
    name: row.name,
    text: row.note ?? "",
    left: place.left,
    top: place.top,
    bottom: place.bottom,
  });
  const hoverNote = (row: ProfileRow, icon: DOMRect | null) => {
    if (note?.editing || menu) return;
    clearTimeout(noteTimer.current);
    if (icon) setNote({ anchor: noteAnchor(row, icon), editing: false });
    else noteTimer.current = setTimeout(() => setNote((shown) => (shown?.editing ? shown : null)), NOTE_HIDE_DELAY);
  };
  const editNote = (row: ProfileRow, icon?: DOMRect) => {
    clearTimeout(noteTimer.current);
    // From the menu: under the note icon, or under the name of the row.
    const line = document.querySelector(`[data-id="${CSS.escape(row.id)}"] .col-name`)?.getBoundingClientRect();
    const mark = document.querySelector(`[data-note="${CSS.escape(row.id)}"]`)?.getBoundingClientRect();
    const place = icon ?? mark ?? (line && { left: line.left + line.width / 3, top: line.top, bottom: line.bottom });
    if (place) setNote({ anchor: noteAnchor(row, place), editing: true });
  };
  const saveNote = async (id: string, text: string) => {
    try {
      await service.setNote(id, text);
      await reload();
    } catch (error) {
      await showError(tr("Save Error"), error);
    }
  };

  // ---- Groups ----------------------------------------------------------------
  const openGroupDialog = async (group: ProfileRow | null) => {
    try {
      const view = await service.groupForEdit(group?.id ?? null);
      const preselected = selectedRows.map((row) => row.id);
      setModal({
        kind: "element",
        element: (
          <GroupDialog
            service={service}
            view={view}
            preselected={preselected}
            showIcon={showIcons}
            ask={ask as (options: MessageOptions) => Promise<string | null>}
            onDone={(result) => {
              setModal(null);
              if (!result) return;
              setStatus(result.status);
              void selectByName(result.name);
            }}
          />
        ),
      });
    } catch (error) {
      await showError(tr("Error"), error);
    }
  };

  const ungroup = async (row: ProfileRow) => {
    const answer = await ask({
      title: tr("Confirm Ungroup"),
      text: tr(
        "<b>Delete the group '{0}'?</b><br><br>Its profiles are not deleted: they go back to the list.",
        escapeHtml(row.name),
      ),
      rich: true,
      icon: "question",
      buttons: deleteOrCancel(),
    });
    if (answer !== "yes") return;
    try {
      const result = await service.deleteProfiles([row.id]);
      const [done] = result.deleted;
      if (done) setStatus(tr("Ungrouped '{0}' - {1} profiles now visible", done.name, done.ungrouped.length));
      else await showError(tr("Ungroup Failed"), result.failed[0]);
    } catch (error) {
      await showError(tr("Ungroup Failed"), error);
    }
    await reload();
  };

  // ---- Shortcut and launcher scripts -----------------------------------------
  const createShortcut = async (row: ProfileRow) => {
    try {
      const path = await service.createBackupShortcut(row.id, tr("Runs the SaveState backup for the profile '{0}'", row.name));
      addLog(`shortcut: ${path}`);
      setStatus(tr("Shortcut for '{0}' created successfully on the desktop.", row.name));
    } catch (error) {
      await showError(tr("Error Creating Shortcut"), error);
    }
  };

  const showScript = async (kind: "playnite" | "heroic", row: ProfileRow) => {
    try {
      const text = await (kind === "playnite" ? service.playniteScript(row.id) : service.heroicScript(row.id));
      setModal({
        kind: "element",
        element: (
          <ScriptDialog
            kind={kind}
            profile={row.name}
            text={text}
            onOpenFolder={() => {
              service.openScriptsFolder().catch((error) => addLog(`open folder: ${asErrorView(error).message}`));
            }}
            onClose={() => setModal(null)}
          />
        ),
      });
    } catch (error) {
      await showError(tr("Error"), error);
    }
  };

  // ---- New profile: from a drop (shortcut, link, folder) or "New Profile..."
  const creationDeps = (): DropDeps => ({
    service,
    ask,
    setStatus,
    addLog,
    showDialog,
    showPage,
    search: runSearch,
    analyzing: setAnalyzing,
    created: async (id) => {
      await reload();
      setSelection({ ids: [id], anchor: id });
    },
  });
  // ---- Edit Profile and Settings (inline panels) -------------------------
  const editProfile = (row: ProfileRow) => {
    closeSearch();
    setPanel({ kind: "edit", id: row.id });
  };

  const editDone = async (savedName: string | null, extra = "") => {
    setPanel(null);
    if (savedName === null) return;
    setStatus(tr("Profile '{0}' updated.", savedName) + extra);
    await selectByName(savedName);
  };

  /** Loads the rows again and selects one. Names are unique; the ids of a
   *  3.x file change at the first save. */
  const selectByName = async (savedName: string) => {
    lastReading.current += 1;
    const number = lastReading.current;
    const rows = await service.listProfiles().catch(() => null);
    if (!rows || number !== lastReading.current) return;
    setProfiles(rows);
    setCounting(false);
    const row = rows.find((candidate) => candidate.name === savedName);
    setSelection(row ? { ids: [row.id], anchor: row.id } : NO_SELECTION);
  };

  const settingsDone = (saved: SettingsView | null) => {
    setPanel(null);
    if (saved) {
      setShowIcons(saved.showProfileIcons);
      setStatus(tr("Settings saved."));
      void reload();
    }
  };

  // ---- Controller (controller/focus.ts) ------------------------------------
  const controllerDone = (saved: ControllerSettings | null) => {
    setPanel(null);
    if (!saved) return;
    padFocus.setMappings(saved.mappings);
    setStatus(tr("Controller settings saved."));
  };

  /** The arrows and LB/RB: at the first and the last row it stays, as in 3.x. */
  const moveSelection = (step: number) => {
    if (visibleRows.length === 0 || busy) return;
    const at = visibleRows.findIndex((row) => row.id === selection.anchor);
    const { id } = visibleRows[at < 0 ? 0 : Math.min(visibleRows.length - 1, Math.max(0, at + step))];
    setSelection({ ids: [id], anchor: id });
  };

  /** The menu of the row, as a right click in its middle. */
  const openMenu = (row: ProfileRow) => {
    const line = document.querySelector(`[data-id="${CSS.escape(row.id)}"]`);
    line?.scrollIntoView({ block: "nearest" });
    const box = line?.getBoundingClientRect();
    if (!box) return;
    closeNote();
    setMenu({ row, x: box.left + box.width / 3, y: box.top + box.height / 2 });
  };

  const askToClose = async () => {
    const answer = await ask({
      title: "SaveState",
      text: tr("<b>Close SaveState?</b>"),
      rich: true,
      icon: "question",
      buttons: [
        { id: "ok", label: tr("Close") },
        { id: "cancel", label: tr("Cancel"), reject: true, isDefault: true },
      ],
    });
    // As the X of the title bar: in the tray when something still needs it.
    if (answer === "ok") await service.close();
  };

  /** What has no button of its own on the Home. */
  const padAction = (action: string) => {
    if (busy || cloudBusy) return;
    if (action === "back") void askToClose();
    else if (action === "delete") void deleteSelected();
    else if (action === "context_menu" && current) openMenu(current);
    else if (action === "backup_all" && profiles.length >= MIN_PROFILES_FOR_ALL) void backupAll();
  };

  /** A shortcut works on its own profile, or on the selected ones. */
  const padShortcut = async (shortcut: ControllerShortcut, background: boolean, free: boolean) => {
    const { action, targetProfile } = shortcut;
    const named = PROFILE_ACTIONS.has(action) && targetProfile !== "";
    const target = named ? profiles.find((row) => row.name === targetProfile) : undefined;
    if (named && !target) {
      setStatus(tr("Profile not found: {0}", targetProfile));
      if (background) toast(false, tr("Controller Shortcuts"), tr("Profile not found: {0}", targetProfile));
      return;
    }
    const rows = target ? [target] : selectedRows;
    if (busy || cloudBusy) {
      if (background) toast(false, tr("Controller Shortcuts"), tr("Another operation is already in progress."));
      return;
    }
    if (action === "backup") {
      await backupRows(rows, background);
      return;
    }
    if (action === "backup_all") {
      if (profiles.length > 0) await backupAll(background);
      return;
    }
    // The others open something or ask: the window must be seen.
    if (background) await service.showWindow();
    if (!free) return;
    if (target) setSelection({ ids: [target.id], anchor: target.id });
    const [row] = rows;
    if (action === "restore") await restoreRows(rows);
    else if (action === "delete") await deleteRows(rows);
    else if (action === "manage_backups" && row) setModal({ kind: "manage", profile: row });
    else if (action === "context_menu" && row) openMenu(row);
  };

  // The latest functions, for a manager that lives longer than one drawing.
  useEffect(() => {
    padFocus.setHome({
      move: moveSelection,
      run: padAction,
      shortcut: (shortcut, background, free) => void padShortcut(shortcut, background, free),
    });
  });
  useEffect(() => () => padFocus.setHome(null), []);
  useEffect(() => {
    let live = true;
    let stop: (() => void) | undefined;
    let known = 0;
    void service
      .onController((event) => {
        if (event.type !== "connected") return;
        if (event.count > known) setStatus(tr("Controller {0} connected.", event.count));
        known = event.count;
      })
      .then((unlisten) => (live ? (stop = unlisten) : unlisten()));
    return () => {
      live = false;
      stop?.();
    };
  }, [service]);

  // ---- Upload to Cloud (3.x _upload_selected_profiles_to_cloud) ----------
  const uploadSelected = async () => {
    try {
      const local = await service.cloudLocal();
      const withBackups = new Set(local.folders.filter((row) => row.backups > 0).map((row) => row.folder));
      const wanted = local.profiles.filter((profile) => selectedRows.some((row) => row.id === profile.id));
      const folders = [...new Set(wanted.flatMap((profile) => profile.folders))].filter((folder) => withBackups.has(folder));
      if (folders.length === 0) {
        await ask({ title: tr("No Backups"), text: tr("<b>The selected profiles have no backups yet.</b> Make a backup, then upload it."), rich: true, icon: "information" });
        return;
      }
      if (cloud.connection !== "on") {
        setStatus(tr("Connecting..."));
        const problem = await cloud.connect();
        if (problem) {
          setStatus(tr("Connection Failed"));
          await ask({ title: tr("Connection Failed"), text: cloudError(cloud.provider, problem), rich: true, icon: "warning" });
          return;
        }
      }
      setUploadingIds(selectedRows.map((row) => row.id));
      await cloud.transferNow("upload", folders);
    } catch (error) {
      await showError(tr("Cloud Sync"), error);
    } finally {
      setUploadingIds([]);
    }
  };

  const menuActions: MenuActions = {
    upload: () => void uploadSelected(),
    edit: editProfile,
    note: (row) => editNote(row),
    createGroup: () => void openGroupDialog(null),
    editGroup: (row) => void openGroupDialog(row),
    ungroup: (row) => void ungroup(row),
    shortcut: (row) => void createShortcut(row),
    playnite: (row) => void showScript("playnite", row),
    heroic: (row) => void showScript("heroic", row),
  };

  const onDropped = (drop: DropArgs) => handleDrop(drop, creationDeps());

  // ---- Layout ------------------------------------------------------------
  const backupText = busy
    ? tr("✕ Cancel Backup")
    : backupMode === "all"
      ? tr("Backup All")
      : selectedRows.length > 1
        ? tr("Backup Selected")
        : tr("Backup");
  const hasToggle = profiles.length >= 3 && !busy;
  const backupEnabled = busy ? job?.kind === "backup" : backupMode === "all" ? hasProfiles : hasSelection;
  const backupTooltip = backupMode === "all" ? tr("Back up ALL profiles sequentially") : tr("Back up the selected profile");
  // Nothing else to say: who makes the automatic backups, if not this window.
  const runnerText =
    runner.state === "otherProgram"
      ? tr("Another SaveState is already making the automatic backups.")
      : runner.state === "failed"
        ? tr("Automatic backup is not running: {0}", errorLine(runner.error))
        : "";
  // A message that must stay is hidden by the ones that come and go only for
  // a while.
  useEffect(() => {
    if (!runnerText || !status) return;
    const timer = setTimeout(() => setStatus(""), STATUS_OVER_NOTICE_MS);
    return () => clearTimeout(timer);
  }, [runnerText, status]);
  const transfer = cloud.transfer;
  const statusText = job
    ? `${job.label} ${job.percent}%`
    : transfer
      ? panel?.kind === "cloud"
        ? "" // The panel has its own bar.
        : transfer.cancelling
          ? tr("Cancelling operation...")
          : `${transfer.label} ${transfer.percent}%`
      : status || runnerText;
  const cloudPanel = panel?.kind === "cloud" ? panel : null;
  /** The buttons of the title bar would close it without an answer. */
  const editingTheme = panel?.kind === "settings" ? themeEditor : "closed";
  const inStep = panel?.kind === "step" || editingTheme !== "closed";
  const toggleSettings = () => {
    if (cloudPanel) setPanel({ kind: "cloud", settings: !cloudPanel.settings });
    else setPanel(panel?.kind === "settings" ? null : { kind: "settings" });
  };

  return (
    <div className="main-window">
      <div
        className="title-bar"
        onMouseDown={(event) => {
          if (event.button === 0 && event.target === event.currentTarget) void service.startDragging();
        }}
      >
        <span className="title-label" onMouseDown={(event) => event.button === 0 && void service.startDragging()}>
          SaveState - 4.0
        </span>
        <UpdateIndicator update={update} onClick={() => setUpdateOpen(true)} />
        <span className="title-spacer" onMouseDown={(event) => event.button === 0 && void service.startDragging()} />
        <button
          type="button"
          className={`title-button controller-button ${panel?.kind === "controller" ? "lit" : ""}`}
          title={tr("Controller Settings")}
          disabled={busy || cloudBusy || inStep}
          onClick={() => setPanel(panel?.kind === "controller" ? null : { kind: "controller" })}
        >
          <Icon name="controller" size={20} />
        </button>
        <button type="button" className="title-button" onClick={toggleTheme} disabled={busy || editingTheme !== "closed"}>
          <Icon name={shownTheme.base === "dark" ? "sun" : "moon"} size={16} />
        </button>
        <span className="title-slot settings-slot">
          <button
            type="button"
            className="title-button"
            data-pad-key={cloudPanel ? "View/Select" : undefined}
            disabled={busy || cloudBusy || inStep}
            title={cloudPanel ? tr("Cloud Settings") : undefined}
            onClick={toggleSettings}
          >
            <Icon name={cloudPanel ? "cloudOption" : "settings"} size={20} />
          </button>
        </span>
        <button type="button" className="title-button" onClick={() => void service.minimize()}>
          <MinimizeGlyph />
        </button>
        <button type="button" className="title-button close-button" onClick={() => void service.close()}>
          <CloseGlyph />
        </button>
      </div>

      {/* With a panel open the Home parts stay mounted but hidden (CSS). */}
      <div className={`content ${panel && editingTheme !== "look" ? "panel-open" : ""}`} inert={editingTheme === "look"}>
        {panel?.kind === "edit" && (
          <ProfileEditor
            service={service}
            profileId={panel.id}
            showIcon={showIcons}
            iconKey={profiles.find((row) => row.id === panel.id)?.icon ?? null}
            ask={ask as (options: MessageOptions) => Promise<string | null>}
            addLog={addLog}
            onDone={(name, extra) => void editDone(name, extra)}
          />
        )}
        {panel?.kind === "settings" && (
          <SettingsPanel
            service={service}
            version={info.version}
            themes={themes}
            triedTheme={triedTheme}
            onTryTheme={setTriedTheme}
            onSaveTheme={saveTheme}
            onThemesInUse={(inUse) => setThemes(choiceOf(inUse))}
            onThemeEditor={setThemeEditor}
            ask={ask as (options: MessageOptions) => Promise<string | null>}
            addLog={addLog}
            onCheckUpdates={() => {
              setUpdateOpen(true);
              if (["idle", "upToDate", "available", "failed"].includes(update.state)) {
                service.checkForUpdate().catch((error) => addLog(`updates: ${asErrorView(error).message}`));
              }
            }}
            onDone={settingsDone}
          />
        )}
        {panel?.kind === "controller" && (
          <ControllerPanel
            service={service}
            profiles={profiles.map((row) => row.name)}
            selected={current?.name ?? null}
            ask={ask as (options: MessageOptions) => Promise<string | null>}
            addLog={addLog}
            onDone={controllerDone}
          />
        )}
        {cloudPanel && (
          <CloudPanel
            service={service}
            cloud={cloud}
            profiles={profiles}
            ask={ask as (options: MessageOptions) => Promise<string | null>}
            addLog={addLog}
            setStatus={setStatus}
            settingsOpen={cloudPanel.settings}
            onSettingsDone={() => setPanel({ kind: "cloud", settings: false })}
            onExit={() => setPanel(null)}
            covered={modal !== null || messageBox !== null}
          />
        )}
        {panel?.kind === "step" && panel.element}
        <fieldset className="group profiles-group">
          <legend>{tr("Profiles")}</legend>
          <div className="group-body">
            {profiles.length === 0 ? (
              <EmptyStateWidget />
            ) : (
              <ProfileListManager
                rows={visibleRows}
                allRows={profiles}
                counting={counting}
                selection={selection}
                onSelectionChange={setSelection}
                onToggleFavorite={toggleFavorite}
                onOpen={openSaveFolder}
                onContextMenu={(row, x, y) => {
                  closeNote();
                  setMenu({ row, x, y });
                }}
                iconFor={iconFor}
                onDelete={() => void deleteSelected()}
                onNoteHover={hoverNote}
                onNoteClick={editNote}
                onScroll={() => {
                  if (note && !note.editing) closeNote();
                }}
                disabled={busy}
                uploading={transfer ? { ids: uploadingIds, percent: transfer.percent } : undefined}
              />
            )}
          </div>
        </fieldset>

        <fieldset className="group actions-group">
          <legend>{tr("Actions")}</legend>
          <div className="group-body">
            <CenteredIconButton
              className={`action-button backup-button ${busy ? "cancel-mode" : ""} ${hasToggle ? "with-toggle" : ""} ${hasToggle && backupText.length > LONG_BACKUP_TEXT ? "long-text" : ""}`}
              icon={busy ? undefined : <Icon name="backup" size={26} />}
              text={backupText}
              disabled={!backupEnabled || cloudBusy}
              tooltip={busy ? undefined : backupTooltip}
              onClick={onBackup}
              padAction="backup"
            >
              {hasToggle && (
                <button
                  type="button"
                  className="backup-toggle"
                  title={backupMode === "all" ? tr("Switch to 'Backup Single' mode") : tr("Switch to 'Backup All' mode - Click to toggle")}
                  onClick={() => setBackupMode(backupMode === "all" ? "single" : "all")}
                >
                  {backupMode === "all" ? <MinusGlyph size={11} /> : <PlusGlyph size={11} />}
                </button>
              )}
            </CenteredIconButton>
            <CenteredIconButton
              className="action-button restore-button"
              icon={<Icon name="restore" size={26} />}
              text={hasSelection ? tr("Restore") : tr("Restore from ZIP")}
              disabled={busy || cloudBusy}
              onClick={onRestore}
              padAction="restore"
            />
            <CenteredIconButton
              className="action-button manage-button"
              icon={<ManageBackupsIcon size={26} />}
              text={tr("Manage Backups")}
              disabled={busy || cloudBusy || !hasSelection}
              onClick={() => current && setModal({ kind: "manage", profile: current })}
              padAction="manage_backups"
            />
          </div>
        </fieldset>

        <div className="general-row">
          <fieldset className="group general-group">
            <legend>{tr("General")}</legend>
            <div className="group-body">
              <CenteredIconButton
                className="general-button"
                icon={<Icon name="newProfile" size={20} />}
                text={tr("New Profile...")}
                disabled={busy}
                onClick={() => void handleNewProfile(creationDeps())}
                padGeneral="backup"
              />
              <CenteredIconButton
                className="general-button"
                icon={<Icon name="findGames" size={20} />}
                text={tr("Find Games")}
                disabled={busy}
                onClick={() => void handleFindGames(creationDeps())}
                padGeneral="restore"
              />
              <CenteredIconButton
                className="general-button"
                icon={<Icon name="openFolder" size={20} />}
                text={tr("Open Backup Folder")}
                disabled={busy || !hasProfiles}
                onClick={openBackupFolder}
                padGeneral="manage_backups"
              />
            </div>
          </fieldset>
          <fieldset className="group cloud-group">
            <div className="group-body">
              <CenteredIconButton
                className="general-button cloud-button"
                icon={<Icon name="cloudSync" size={20} />}
                text={tr("Cloud Sync")}
                disabled={busy}
                onClick={() => {
                  closeSearch();
                  setPanel({ kind: "cloud", settings: false });
                }}
                padGeneral="context_menu"
              />
            </div>
          </fieldset>
        </div>

        <div className="bottom-row">
          {search !== null && (
            <input
              ref={searchBox}
              className="search-box"
              value={search}
              placeholder={tr("Type to search profiles...")}
              onChange={(event) => writeSearch(event.target.value)}
            />
          )}
          <span className="bottom-spacer" />
          <LogButton service={service} open={logOpen} onToggle={() => setLogOpen(!logOpen)} />
        </div>

        {logOpen && !panel && <ConsoleLog service={service} onClose={() => setLogOpen(false)} />}
      </div>

      {editingTheme === "closed" && <ThemeNotice back={themeName(triedTheme ? themeOf(themes) : theme.base === "dark" ? DARK : LIGHT)} onBack={leaveTheme} />}
      <div className="status-bar">
        <span className="status-text">{statusText}</span>
        {(busy || cloudBusy || searching || analyzing) && <BusyIndicator />}
        <span className="size-grip" onMouseDown={(event) => event.button === 0 && void service.startResizing()} />
      </div>

      {modal?.kind === "restore" && (
        <RestoreDialog
          service={service}
          profile={modal.profile}
          onDone={(archive) => {
            setModal(null);
            if (archive) void restoreArchive(modal.profile, archive);
            else setStatus(tr("Backup selection cancelled."));
          }}
        />
      )}
      {modal?.kind === "group" && (
        <GroupMemberSelectionDialog
          group={modal.profile}
          onDone={(members) => {
            setModal(null);
            if (members?.length) void restoreLatest(members);
          }}
        />
      )}
      {modal?.kind === "manage" && (
        <ManageBackupsDialog
          service={service}
          profile={modal.profile}
          ask={ask as (options: MessageOptions) => Promise<string | null>}
          onClose={() => {
            setModal(null);
            void reload();
          }}
        />
      )}
      {menu && (
        <ProfileContextMenu
          row={menu.row}
          selectionCount={selection.ids.includes(menu.row.id) ? selection.ids.length : 1}
          cloud={!cloud.usable ? "off" : cloudBusy || cloud.connection === "connecting" ? "busy" : "ready"}
          x={menu.x}
          y={menu.y}
          actions={menuActions}
          onClose={() => setMenu(null)}
        />
      )}
      {note && (
        <NotePopupWidget
          key={`${note.anchor.id}-${note.editing}`}
          anchor={note.anchor}
          editing={note.editing}
          onSave={(text) => void saveNote(note.anchor.id, text)}
          onClose={closeNote}
        />
      )}
      {modal?.kind === "element" && modal.element}
      {updateOpen && <UpdateDialog service={service} update={update} onClose={() => setUpdateOpen(false)} />}
      {messageBox}
      <DragDropOverlay service={service} enabled={!busy && !modal && !messageBox && !panel && !searching && !updateOpen} onDrop={onDropped} />
      {searchOverlay}
    </div>
  );
}
