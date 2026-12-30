// useCloud.tsx — what the window knows about the cloud: the forms, the
// connection, the two sides of the table and the running transfer. It
// lives in the main window, not in the Cloud panel, so a transfer goes on
// when the panel closes and "Upload to Cloud" works from the Home.
//
// "Connected" is a state of the page: the folders of the cloud were listed
// and shown. The service opens a new connection for each operation, so a
// server that goes away is noticed at the next one.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import type { Service } from "../api/service";
import {
  asErrorView,
  type CloudAutoLinkView,
  type CloudFolderRow,
  type CloudLocalView,
  type CloudSetupView,
  type CloudSyncView,
  type ErrorView,
  type GoogleAddress,
  type ProviderId,
} from "../api/types";
import { errorHtml } from "../common/errors";
import { plainText } from "../common/format";
import { tr } from "../common/i18n";
import { oneLine } from "../common/log";
import { providerName } from "../common/notices";
import { type MessageOptions, yesNo } from "../dialogs/Dialog";
import {
  cloudError,
  connectionLost,
  deleteMessage,
  downloadMessage,
  linkError,
  loginPages,
  type TransferMessage,
  uploadMessage,
} from "./cloudMessages";
import { CloudProfileLinkDialog } from "./CloudProfileLinkDialog";
import { storageCheck } from "./cloudTable";
import { RommLinkDialog, type RommLinkAnswer } from "./RommLinkDialog";
import { isEmulatorFolder, profileOf, rommLinked } from "./rommLinks";

export type Connection = "off" | "connecting" | "on";
export type TransferKind = "upload" | "download" | "delete";

export interface Transfer {
  kind: TransferKind;
  folders: string[];
  percent: number;
  label: string;
  cancelling: boolean;
}

interface Deps {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  setStatus: (text: string) => void;
  /** The profile list changed (a folder was linked, backups came down). */
  reloadProfiles: () => void;
  /** Shows a dialog over the window and waits for its answer. */
  showDialog: <T>(make: (done: (value: T) => void) => ReactNode) => Promise<T>;
}

export interface Cloud {
  setup: CloudSetupView | null;
  provider: ProviderId;
  connection: Connection;
  /** The active service is set up: connected, or ready to connect. */
  usable: boolean;
  /** The backup folders of this computer; null while they are read. */
  local: CloudLocalView | null;
  /** The folders in the cloud; null when not connected. */
  remote: CloudFolderRow[] | null;
  /** Downloaded folders this session found without a profile. */
  needsSetup: ReadonlySet<string>;
  transfer: Transfer | null;
  /** The Google sign-in that waits for the browser (`url` empty = starting). */
  signIn: GoogleAddress | null;
  loadSetup: () => Promise<CloudSetupView | null>;
  loadLocal: () => Promise<void>;
  setProvider: (provider: ProviderId) => Promise<void>;
  /** null = connected, or not wanted any more; else what went wrong. */
  connect: () => Promise<ErrorView | null>;
  disconnect: () => void;
  /** Reads both sides again; null or what went wrong. */
  refresh: () => Promise<ErrorView | null>;
  googleSignIn: () => Promise<ErrorView | null>;
  cancelSignIn: () => void;
  googleLogout: () => Promise<boolean>;
  transferNow: (kind: TransferKind, folders: string[]) => Promise<void>;
  cancelTransfer: () => void;
  /** "Set Up Downloaded Backup"; true when the folder has a profile now. */
  setUpFolder: (folder: string, announce: boolean) => Promise<boolean>;
  /** "Link to RomM" for one profile. */
  linkRomm: (folder: string) => Promise<void>;
}

export function useCloud({ service, ask, addLog, setStatus, reloadProfiles, showDialog }: Deps): Cloud {
  const [setup, setSetup] = useState<CloudSetupView | null>(null);
  const [connection, setConnection] = useState<Connection>("off");
  const [local, setLocal] = useState<CloudLocalView | null>(null);
  const [remote, setRemote] = useState<CloudFolderRow[] | null>(null);
  const [needsSetup, setNeedsSetup] = useState<ReadonlySet<string>>(new Set());
  const [transfer, setTransfer] = useState<Transfer | null>(null);
  const [signIn, setSignIn] = useState<GoogleAddress | null>(null);
  /** Grows at each change of connection: an answer of an older one is dropped. */
  const turn = useRef(0);
  /** `remote` at once, also for who called `connect` before the page was
   *  drawn again: "Upload to Cloud" checks the room right after it. */
  const listed = useRef<CloudFolderRow[] | null>(null);
  const showRemote = useCallback((folders: CloudFolderRow[] | null) => {
    listed.current = folders;
    setRemote(folders);
  }, []);
  const readings = useRef({ asked: 0, shown: 0 });
  const running = useRef(false);
  const signInCancelled = useRef(false);
  /** Profiles the user left without a game in RomM: not asked again at the
   *  next upload (a PC game is often not there). */
  const leftUnlinked = useRef(new Set<string>());
  const provider = setup?.activeProvider ?? "google_drive";

  useEffect(() => {
    const stops: (() => void)[] = [];
    let live = true;
    const follow = (listening: Promise<() => void>) => {
      void listening.then((stop) => (live ? stops.push(stop) : stop()));
    };
    follow(
      service.onEvent((event) => {
        if (event.type !== "jobProgress" || event.kind !== "cloud" || event.total <= 0) return;
        const percent = Math.min(100, Math.round((event.done / event.total) * 100));
        setTransfer((current) => (current ? { ...current, percent } : current));
      }),
    );
    follow(service.onGoogleSignIn((address) => setSignIn((current) => (current ? address : current))));
    return () => {
      live = false;
      for (const stop of stops) stop();
    };
  }, [service]);

  const loadSetup = useCallback(async () => {
    try {
      const loaded = await service.cloudSetup();
      setSetup(loaded);
      return loaded;
    } catch (error) {
      addLog(`cloud settings: ${asErrorView(error).message}`);
      return null;
    }
  }, [service, addLog]);

  /** This computer, compared by the engine with the last listing of the
   *  cloud. Two readings can cross: the one asked last wins. */
  const loadLocal = useCallback(async () => {
    const mine = ++readings.current.asked;
    const isOld = () => mine < readings.current.shown;
    try {
      const view = await service.cloudLocal();
      if (isOld()) return;
      setLocal(view);
    } catch (error) {
      addLog(`cloud, local backups: ${asErrorView(error).message}`);
      if (isOld()) return;
      setLocal((current) => current && { ...current, compared: null });
    }
    readings.current.shown = mine;
  }, [service, addLog]);

  const drop = useCallback(() => {
    turn.current += 1;
    setConnection("off");
    showRemote(null);
  }, [showRemote]);

  const connect = useCallback(async () => {
    const mine = ++turn.current;
    setConnection("connecting");
    try {
      const folders = await service.cloudFolders();
      if (mine !== turn.current) return null;
      await loadLocal();
      if (mine !== turn.current) return null;
      showRemote(folders);
      setConnection("on");
      return null;
    } catch (error) {
      const problem = asErrorView(error);
      addLog(`cloud: ${problem.message}`);
      if (mine !== turn.current) return null;
      setConnection("off");
      showRemote(null);
      return problem;
    }
  }, [service, addLog, loadLocal, showRemote]);

  const refresh = async () => {
    void loadLocal();
    if (connection !== "on") return null;
    const mine = turn.current;
    try {
      const folders = await service.cloudFolders();
      await loadLocal();
      if (mine === turn.current) showRemote(folders);
      return null;
    } catch (error) {
      const problem = asErrorView(error);
      addLog(`cloud: ${problem.message}`);
      if (mine !== turn.current) return null;
      if (connectionLost(problem.code)) drop();
      // The engine does not trust the old listing any more.
      void loadLocal();
      return problem;
    }
  };

  // The background sent something: the table must not keep the old counts.
  const latestRefresh = useRef(refresh);
  useEffect(() => {
    latestRefresh.current = refresh;
  });
  useEffect(() => {
    let live = true;
    const listening = service.onAutoBackup((event) => {
      const sent = event.type === "uploadDone" || (event.type === "syncDone" && event.uploaded > 0);
      if (live && sent) void latestRefresh.current();
    });
    return () => {
      live = false;
      void listening.then((stop) => stop());
    };
  }, [service]);

  const setProvider = async (next: ProviderId) => {
    if (next === provider) return;
    drop();
    setSetup((current) => (current ? { ...current, activeProvider: next } : current));
    try {
      await service.cloudSetProvider(next);
    } catch (error) {
      addLog(`cloud provider: ${asErrorView(error).message}`);
    }
    await loadSetup();
  };

  const googleSignIn = async () => {
    signInCancelled.current = false;
    setSignIn({ url: "", opened: true });
    try {
      await service.cloudGoogleLogin(loginPages());
    } catch (error) {
      const problem = asErrorView(error);
      addLog(`Google Drive: ${problem.message}`);
      return signInCancelled.current || problem.code === "cancelled" ? null : problem;
    } finally {
      setSignIn(null);
    }
    await loadSetup();
    return connect();
  };

  const cancelSignIn = () => {
    signInCancelled.current = true;
    service.cancelJob().catch((error) => addLog(`cancel: ${asErrorView(error).message}`));
  };

  const googleLogout = async () => {
    const stored = await service.cloudGoogleLogout();
    drop();
    await loadSetup();
    return stored;
  };

  /** Enough room under the limit of the cloud settings, or a yes. */
  const roomForUpload = async (settings: CloudSetupView | null) => {
    const sync = settings?.sync;
    const check = storageCheck(listed.current, sync?.maxCloudStorageEnabled ? sync.maxCloudStorageGb : null);
    if (check.state === "ok") return true;
    if (check.state === "reached") {
      await ask({
        title: tr("Storage Limit Reached"),
        text: tr(
          "<b>The cloud storage limit is reached:</b> {0} GB of {1} GB.\n\nDelete old backups or raise the limit in the cloud settings.",
          check.usedGb,
          check.limitGb,
        ),
        rich: true,
        icon: "warning",
      });
      return false;
    }
    const answer = await ask({
      title: tr("Storage Warning"),
      text: tr(
        "<b>The cloud storage is at {0}% of the limit</b> ({1} GB of {2} GB).\n\n<b>Continue with the upload?</b>",
        check.percent,
        check.usedGb,
        check.limitGb,
      ),
      rich: true,
      icon: "warning",
      buttons: yesNo(true),
    });
    return answer === "yes";
  };

  const setUpFolder = async (folder: string, announce: boolean) => {
    let info;
    try {
      info = await service.cloudLinkInfo(folder);
    } catch (error) {
      await ask({ title: tr("Cannot Link Backup"), text: linkError(asErrorView(error)), rich: true, icon: "warning" });
      return false;
    }
    if (info.special) {
      await ask({
        title: tr("Special Backup"),
        text: tr(
          "<b>These are backups of an emulator.</b> First add the emulator on this computer, dropping it on the SaveState window; then link the backups.",
        ),
        rich: true,
        icon: "warning",
      });
      return false;
    }
    if (info.paths.length === 0) {
      await ask({
        title: tr("Backup Manifest Unavailable"),
        text: tr(
          "<b>This backup does not say where its saves go.</b> First add a profile for this game on this computer.",
        ),
        rich: true,
        icon: "warning",
      });
      return false;
    }
    const linked = await showDialog<boolean>((done) => (
      <CloudProfileLinkDialog service={service} info={info} ask={ask} onDone={done} />
    ));
    if (!linked) return false;
    setNeedsSetup((current) => new Set([...current].filter((other) => other !== folder)));
    void loadLocal();
    reloadProfiles();
    if (announce) setStatus(tr("The backups of '{0}' are linked: now you can restore them from the list of the profiles.", folder));
    return true;
  };

  const askRommGame = (folder: string, linked: boolean, step?: { at: number; of: number }) =>
    showDialog<RommLinkAnswer>((done) => (
      <RommLinkDialog key={folder} {...{ service, folder, linked, step, ask }} name={profileOf(local, folder)} emulator={isEmulatorFolder(local, folder)} onDone={done} />
    ));

  const linkRomm = async (folder: string) => {
    if ((await askRommGame(folder, rommLinked(setup)?.has(folder) ?? false)) !== "linked") return;
    leftUnlinked.current.delete(folder);
    await loadSetup();
    // The game can have backups of another computer already.
    void latestRefresh.current();
  };

  /** RomM: asks for the game of each profile that has none. Returns the
   *  folders to send: without the ones the user left out just now. */
  const linkBeforeUpload = async (folders: string[], settings: CloudSetupView | null) => {
    const linked = rommLinked(settings);
    if (!linked) return folders;
    const without = folders.filter((folder) => !linked.has(folder));
    const toAsk = without.filter((folder) => !leftUnlinked.current.has(folder));
    let stopped = false;
    let changed = false;
    for (const [index, folder] of toAsk.entries()) {
      const answer = stopped ? "cancel" : await askRommGame(folder, false, { at: index + 1, of: toAsk.length });
      if (answer === "cancel") stopped = true;
      if (answer === "linked") changed = true;
      else leftUnlinked.current.add(folder);
    }
    if (changed) await loadSetup();
    const ready = folders.filter((folder) => linked.has(folder) || !leftUnlinked.current.has(folder));
    const out = folders.length - ready.length;
    if (out > 0) addLog(`RomM: ${out} profile(s) without a game left out of the upload`);
    // Nothing left and nothing asked: the service says why.
    return ready.length === 0 && toAsk.length === 0 ? folders : ready;
  };

  /** After a download: each folder without a profile asks for one, until
   *  the user says no (3.x went on asking for all of them). */
  const offerSetup = async (view: CloudSyncView, links: CloudAutoLinkView) => {
    let linked = links.linked.length;
    let pending = links.needsSetup.length;
    if (!view.cancelled) {
      for (const folder of links.needsSetup) {
        if (!(await setUpFolder(folder, false))) break;
        linked += 1;
        pending -= 1;
      }
    }
    return downloadMessage(provider, view, linked, pending);
  };

  /** Runs the transfer; returns what makes the words for its result. */
  const runTransfer = async (kind: TransferKind, folders: string[]): Promise<() => Promise<TransferMessage>> => {
    if (kind === "delete") {
      const view = await service.cloudDelete(folders);
      return async () => deleteMessage(provider, view, folders.length);
    }
    const view = await service.cloudSync(kind, folders);
    if (kind === "upload") return async () => uploadMessage(provider, view, folders.length);
    // Every asked folder, not only the ones with new files: one that came
    // down last time may still be without a profile.
    const links = await service.cloudAutoLink(folders);
    setNeedsSetup((current) => {
      const next = new Set([...current, ...links.needsSetup]);
      for (const folder of links.linked) next.delete(folder);
      return next;
    });
    return () => offerSetup(view, links);
  };

  const transferNow = async (kind: TransferKind, wanted: string[]) => {
    if (running.current) {
      await ask({
        title: tr("Operation in Progress"),
        text: errorHtml({ code: "busy" }),
        rich: true,
        icon: "warning",
      });
      return;
    }
    if (wanted.length === 0) return;
    running.current = true;
    const name = providerName(provider);
    const label = {
      upload: tr("Uploading to {0}...", name),
      download: tr("Downloading from {0}...", name),
      delete: tr("Deleting from {0}...", name),
    }[kind];
    const settings = setup ?? (await loadSetup());
    let folders = wanted;
    let words: () => Promise<TransferMessage>;
    try {
      if (kind === "upload") folders = await linkBeforeUpload(wanted, settings);
      if (folders.length === 0) return;
      if (kind === "upload" && !(await roomForUpload(settings))) return;
      setTransfer({ kind, folders, percent: 0, label, cancelling: false });
      setStatus(label);
      words = await runTransfer(kind, folders);
    } catch (error) {
      const problem = asErrorView(error);
      if (connectionLost(problem.code)) drop();
      const message: TransferMessage =
        problem.code === "cancelled"
          ? { ok: false, title: tr("Operation cancelled"), text: tr("The operation was stopped. Files already transferred: {0}.", 0), box: false }
          : {
              ok: false,
              title: problem.code === "busy" ? tr("Operation in Progress") : tr("Cloud Sync"),
              text: cloudError(provider, problem),
              box: true,
            };
      words = async () => message;
    } finally {
      running.current = false;
      setTransfer(null);
    }
    void latestRefresh.current();
    if (kind === "download") reloadProfiles();
    const result = await words();
    const text = plainText(result.text);
    addLog(`cloud ${kind}: ${result.title}: ${text.replace(/\s*\n+\s*/g, " | ")}`);
    setStatus(result.box ? result.title : oneLine(text));
    if (settings?.sync.showSyncNotifications ?? true) {
      service
        .showToast({ ok: result.ok, title: result.title, message: text })
        .catch((error) => addLog(`toast: ${asErrorView(error).message}`));
    }
    // A good result is in the status line and in the notification.
    if (result.box) {
      await ask({ title: result.title, text: result.text, rich: true, icon: result.ok ? "information" : "warning" });
    }
  };

  const cancelTransfer = () => {
    setTransfer((current) => (current ? { ...current, cancelling: true } : current));
    setStatus(tr("Cancelling operation..."));
    service.cancelJob().catch((error) => addLog(`cancel: ${asErrorView(error).message}`));
  };

  return {
    setup,
    provider,
    connection,
    usable: connection === "on" || (setup?.configured.includes(provider) ?? false),
    local,
    remote,
    needsSetup,
    transfer,
    signIn,
    loadSetup,
    loadLocal,
    setProvider,
    connect,
    disconnect: drop,
    refresh,
    googleSignIn,
    cancelSignIn,
    googleLogout,
    transferNow,
    cancelTransfer,
    setUpFolder,
    linkRomm,
  };
}
