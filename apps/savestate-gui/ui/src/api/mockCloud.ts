// mockCloud.ts — the cloud of the browser preview: no network, no files.
// `?cloud=` picks what to see:
//   (nothing)   nothing configured; Google signs in after 4 seconds
//   ready       Google Drive signed in and connected at start
//   saved       every service configured, not connected, passwords saved
//   error       as "saved", but no server answers
//   password    as "saved", but every password is wrong
//   certificate as "saved", but every certificate is refused
//   slow        as "saved", 10 seconds for each answer, slow transfers
//   nogoogle    a build without the Google client
//   nobrowser   the browser does not open for the Google sign-in
//   full        as "ready", the storage limit almost reached
//   damaged     a damaged settings file and an unreadable password

import type {
  CloudComparedRow,
  CloudFolderRow,
  CloudLocalView,
  CloudSetupView,
  CloudSyncSettings,
  CloudSyncView,
  GoogleAddress,
  ProfileRow,
  ProviderId,
  RommGameRow,
  ServiceEvent,
} from "./types";
import type { Service } from "./service";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const problem = (code: string, message: string, details: string[] = []) => ({ code, message, details });

/** Folders without a profile, as after a download on another computer. */
const LOOSE = new Map([
  ["Dust Rally", 1],
  ["Old Tests", 0],
]);
const MB = 1024 ** 2;

const ROMM_GAMES: [number, string, string, string][] = [
  [11, "Hollow Lantern", "Nintendo Switch", "Hollow Lantern (World).nsp"],
  [12, "Hollow Lantern", "PlayStation 4", "Hollow Lantern (Europe).pkg"],
  [13, "Lunar Farm", "Game Boy Advance", "Lunar Farm (USA, Europe) (Rev 1).gba"],
  [14, "Neon Drift", "PlayStation 2", "Neon Drift (USA).iso"],
  [15, "Neon Drift 2: The Long Road Back to the City of Lights", "Super Nintendo Entertainment System", "Neon Drift 2 - The Long Road Back to the City of Lights (Japan) [T-En].sfc"],
  [16, "Tidal Echo", "Nintendo 64", "Tidal Echo (USA).z64"],
  [17, "Pixel Knights", "Nintendo DS", "Pixel Knights (Europe) (En,Fr,De,Es,It).nds"],
];

export interface MockCloudHost {
  profiles: () => ProfileRow[];
  /** Number of backups of a profile. */
  count: (name: string) => number;
  addProfile: (name: string) => void;
  emit: (event: ServiceEvent) => void;
}

type CloudCalls = Pick<
  Service,
  | "cloudSetup"
  | "cloudSetProvider"
  | "cloudTest"
  | "cloudSaveSetup"
  | "cloudSaveSync"
  | "cloudLocal"
  | "cloudFolders"
  | "cloudStorage"
  | "cloudSync"
  | "cloudDelete"
  | "cloudAutoLink"
  | "cloudLinkInfo"
  | "cloudLink"
  | "rommGames"
  | "rommLinkedGame"
  | "rommLink"
  | "rommPlatforms"
  | "rommCreateGame"
  | "rommNewGame"
  | "cloudGoogleLogin"
  | "cloudGooglePaste"
  | "cloudGoogleLogout"
  | "onGoogleSignIn"
  | "pickFile"
  | "cancelJob"
>;

export function mockCloud(kind: string | null, host: MockCloudHost): CloudCalls {
  const saved = ["saved", "error", "password", "certificate", "slow", "byhand", "noconsoles"].includes(kind ?? "");
  const ready = kind === "ready" || kind === "full";
  let sync: CloudSyncSettings = {
    autoConnectOnStartup: ready,
    autoSyncOnStartup: false,
    autoSyncEnabled: false,
    autoSyncIntervalHours: 12,
    syncAllProfiles: true,
    maxCloudBackupsEnabled: false,
    maxCloudBackupsCount: 5,
    bandwidthLimitEnabled: false,
    bandwidthLimitMbps: 10,
    maxCloudStorageEnabled: kind === "full",
    maxCloudStorageGb: 5,
    showSyncNotifications: true,
  };
  let setup: Omit<CloudSetupView, "sync" | "configured" | "connectAtStart"> = {
    activeProvider: saved ? "webdav" : "google_drive",
    googleAvailable: kind !== "nogoogle",
    googleSignedIn: ready,
    smb: { path: saved ? "\\\\nas\\backup" : "", useCredentials: false, username: "", autoConnect: false, passwordSaved: false },
    ftp: {
      host: saved ? "192.168.1.100" : "",
      port: 21,
      username: saved ? "player" : "",
      basePath: "/",
      useTls: false,
      verifySsl: true,
      passiveMode: true,
      autoConnect: false,
      passwordSaved: saved,
    },
    webdav: {
      url: saved ? "https://cloud.example.com/remote.php/dav/files/player/" : "",
      username: saved ? "player" : "",
      verifySsl: true,
      useDigest: false,
      autoConnect: false,
      passwordSaved: saved,
    },
    git: { repoPath: saved ? "D:\\savestate-backups" : "", remoteUrl: "", branch: "main", autoPush: true, autoPull: true, autoConnect: false },
    romm: { url: saved ? "https://romm.example.com" : "", verifySsl: true, autoConnect: false, passwordSaved: saved },
    rommLinks: saved ? { "Hollow Lantern": 11, "Lunar Farm": 13, "Tidal Echo": 16 } : {},
    corruptCopy: kind === "damaged" ? "C:\\Mock\\config\\cloud_settings.json.corrupt" : null,
    lostPasswords: kind === "damaged" ? ["WebDAV"] : [],
  };
  const library = (): RommGameRow[] =>
    ROMM_GAMES.map(([id, name, platform, file]) => ({
      id,
      name,
      platform,
      file,
      linkedTo: Object.entries(setup.rommLinks).find(([, game]) => game === id)?.[0] ?? null,
    }));
  const size = kind === "full" ? 1500 * MB : 40 * MB;
  /** `same` as here, `newer` than here, and what else the engine found. */
  const remote = new Map<string, { same: number; newer: number; more?: Partial<CloudComparedRow> }>([
    ["Hollow Lantern", { same: 3, newer: 0 }],
    ["Lunar Farm", { same: 1, newer: 0, more: { unsure: 1 } }],
    ["Neon Drift", { same: 1, newer: 0, more: { noRoom: 2 } }],
    ["Pixel Knights", { same: 2, newer: 0, more: { olderInCloud: 1 } }],
    ["Starfall Odyssey", { same: 1, newer: 1 }],
    ["Tidal Echo", { same: 2, newer: 1 }],
    ["Wandering Isles", { same: 0, newer: 4 }],
  ]);
  const stored = (name: string) => {
    const there = remote.get(name);
    return there ? there.same + there.newer + (there.more?.olderInCloud ?? 0) + (there.more?.unsure ?? 0) : 0;
  };
  const compare = (folder: string): CloudComparedRow => {
    const { same, newer, more } = remote.get(folder) ?? { same: 0, newer: 0 };
    const found = { different: 0, noRoom: 0, held: 0, leftOut: 0, olderInCloud: 0, unsure: 0, ...more };
    const toUpload = Math.max(0, host.count(folder) - same - found.noRoom);
    const upToDate = toUpload + newer + found.different + found.noRoom + found.held + found.unsure === 0;
    return { folder, toUpload, toDownload: newer, upToDate, ...found };
  };
  const listeners = new Set<(address: GoogleAddress) => void>();
  let cancelled = false;
  let finishLogin: (() => void) | null = null;

  const configured = (): ProviderId[] => [
    ...(setup.googleSignedIn ? (["google_drive"] as const) : []),
    ...(setup.smb.path ? (["smb"] as const) : []),
    ...(setup.ftp.host ? (["ftp"] as const) : []),
    ...(setup.webdav.url ? (["webdav"] as const) : []),
    ...(setup.git.repoPath ? (["git"] as const) : []),
    ...(setup.romm.url ? (["romm"] as const) : []),
  ];
  const autoConnect = () =>
    ({
      google_drive: sync.autoConnectOnStartup && setup.googleSignedIn,
      smb: setup.smb.autoConnect,
      ftp: setup.ftp.autoConnect,
      webdav: setup.webdav.autoConnect,
      git: setup.git.autoConnect,
      romm: setup.romm.autoConnect,
    })[setup.activeProvider];

  const answer = async () => {
    await sleep(kind === "slow" ? 10_000 : 700);
    if (kind === "error") throw problem("cloudConnect", "connection timed out (os error 10060)");
    if (kind === "certificate") throw problem("cloudCertificate", "invalid peer certificate: UnknownIssuer");
    if (kind === "password") throw problem("cloudAuth", "the server refused the user name or the password");
  };
  const folders = (): CloudFolderRow[] =>
    [...remote.keys()].map((name) => ({
      name,
      backups: stored(name),
      size: stored(name) * size,
      newest: null,
      profile: null,
      usable: true,
    }));

  /** Counts to 100 with the events of a real job; false when cancelled. */
  const run = async () => {
    cancelled = false;
    for (let step = 1; step <= 20; step += 1) {
      await sleep(kind === "slow" ? 1000 : 150);
      if (cancelled) return false;
      host.emit({ type: "jobProgress", kind: "cloud", done: step, total: 20 });
    }
    return true;
  };
  const empty: CloudSyncView = { uploaded: [], downloaded: [], deleted: [], failed: [], skipped: [], unchanged: 0, cancelled: false };
  const files = (folder: string, count: number) => Array.from({ length: count }, (_, index) => `${folder}/Backup_${index + 1}.zip`);
  const known = (folder: string) => host.profiles().some((row) => row.name === folder || row.members.some((one) => one.name === folder));

  return {
    cloudSetup: async () => {
      await sleep(80);
      return { ...setup, sync, configured: configured(), connectAtStart: autoConnect() };
    },
    cloudSetProvider: async (activeProvider) => {
      setup = { ...setup, activeProvider };
    },
    cloudTest: answer,
    cloudSaveSetup: async (form) => {
      const { kind: provider, ...values } = form;
      if ("password" in values) {
        values.passwordSaved = Boolean(values.password) || values.passwordSaved;
        delete values.password;
      }
      setup = { ...setup, [provider]: values };
    },
    cloudSaveSync: async (settings) => {
      sync = settings;
    },
    cloudLocal: async (): Promise<CloudLocalView> => {
      const rows = host.profiles();
      const names = rows.flatMap((row) => (row.isGroup ? row.members.map((one) => one.name) : [row.name]));
      return {
        folders: [
          ...names.map((folder) => ({ folder, backups: host.count(folder), needsSetup: false })),
          ...[...LOOSE].filter(([folder]) => !names.includes(folder)).map(([folder, backups]) => ({ folder, backups, needsSetup: backups > 0 })),
        ],
        profiles: [
          ...rows.map((row) => ({
            id: row.id,
            name: row.name,
            favorite: row.favorite,
            folders: row.isGroup ? row.members.map((one) => one.name) : [row.name],
            isGroup: row.isGroup,
            emulator: false,
          })),
          ...rows.flatMap((row) =>
            row.members.map((one) => ({ id: one.id, name: one.name, favorite: false, folders: [one.name], isGroup: false, emulator: false })),
          ),
        ],
        compared: [...new Set([...names, ...LOOSE.keys(), ...remote.keys()])].map(compare),
      };
    },
    cloudFolders: async () => {
      await answer();
      return folders();
    },
    cloudStorage: async () => {
      await sleep(900);
      const appUsage = folders().reduce((sum, row) => sum + row.size, 0);
      const total = setup.activeProvider === "google_drive" ? 15 * 1024 * MB : null;
      return { total, used: total && 6.2 * 1024 * MB, free: total && 8.8 * 1024 * MB, appUsage };
    },
    cloudSync: async (direction, wanted) => {
      if (!(await run())) return { ...empty, cancelled: true, uploaded: files(wanted[0], 1) };
      if (direction === "download") {
        for (const folder of wanted) if (!known(folder)) LOOSE.set(folder, stored(folder) || 1);
        for (const there of wanted.map((folder) => remote.get(folder))) if (there) there.newer = 0;
        return { ...empty, downloaded: wanted.flatMap((folder) => (known(folder) ? [] : files(folder, stored(folder) || 1))), unchanged: 2 };
      }
      const uploaded = wanted.flatMap((folder) => files(folder, compare(folder).toUpload));
      for (const folder of wanted) remote.set(folder, { newer: 0, ...remote.get(folder), same: host.count(folder) });
      // "Neon Drift" has one file that does not go up, to see the list.
      const failed = wanted.includes("Neon Drift")
        ? [{ folder: "Neon Drift", file: "Backup_9.zip", code: "cloudServer", message: "the server answered 507 (insufficient storage)" }]
        : [];
      return { ...empty, uploaded, failed, unchanged: 2 };
    },
    cloudDelete: async (wanted) => {
      if (!(await run())) return { deleted: [], failed: [], cancelled: true };
      for (const folder of wanted) remote.delete(folder);
      return { deleted: wanted, failed: [], cancelled: false };
    },
    cloudAutoLink: async (wanted) => ({ linked: [], needsSetup: wanted.filter((folder) => !known(folder)) }),
    cloudLinkInfo: async (folder) => ({
      folder,
      platform: "Windows",
      suggestedName: folder,
      paths:
        folder === "Wandering Isles"
          ? ["C:\\Users\\Other\\Saved Games\\Wandering Isles", "C:\\Users\\Other\\AppData\\Local\\Wandering Isles\\config"]
          : [`C:\\Users\\Other\\Saved Games\\${folder}`],
      special: false,
      candidates: host
        .profiles()
        .filter((row) => !row.isGroup)
        .map((row) => ({ id: row.id, name: row.name, paths: [`C:\\Users\\Player\\AppData\\Roaming\\${row.name}`], emulator: false })),
      preferred: null,
    }),
    cloudLink: async (link) => {
      if (link.profile === null && !link.newName.trim()) throw problem("linkEmptyName", "empty name");
      if (link.savePaths?.some((path) => !path.trim())) throw problem("linkInvalidSavePath", "no such path");
      LOOSE.delete(link.folder);
      if (link.profile === null) host.addProfile(link.folder);
    },
    // As the server: every word, then any of them.
    rommGames: async (text) => {
      await answer();
      const words = text.toLowerCase().split(/\s+/).filter(Boolean);
      const has = (game: RommGameRow) => (word: string) => `${game.name} ${game.file}`.toLowerCase().includes(word);
      const all = library().filter((game) => words.every(has(game)));
      const games = all.length > 0 ? all : library().filter((game) => words.some(has(game)));
      return { games, total: words.length === 0 ? 312 : games.length };
    },
    rommLinkedGame: async (folder) => library().find((game) => game.linkedTo === folder) ?? null,
    rommLink: async (folder, game) => {
      const links = Object.entries(setup.rommLinks).filter(([other, linked]) => other !== folder && linked !== game);
      setup = { ...setup, rommLinks: Object.fromEntries(game === null ? links : [...links, [folder, game]]) };
    },
    rommPlatforms: async () => {
      await answer();
      if (kind === "noconsoles") throw problem("cloudForbidden", "the token has no platforms.read");
      const names = [...new Set(ROMM_GAMES.map(([, , platform]) => platform))].sort();
      return [...names.map((name, at) => ({ id: at + 1, name, windows: false })), { id: null, name: "Windows", windows: true }];
    },
    // `?cloud=byhand`: the scan is not started, and the game never comes.
    rommCreateGame: async (name, platform) => {
      await answer();
      if (!/[\p{L}\p{N}]/u.test(name)) throw problem("invalidValue", "name");
      return { platform: platform ?? 9, file: `${name}.dummy`, scan: kind === "byhand" ? "byHand" : "started" };
    },
    rommNewGame: async (_platform, file) => {
      await sleep(1500);
      if (kind === "byhand") return null;
      ROMM_GAMES.push([99, file.replace(".dummy", ""), "Windows", file]);
      return library().at(-1) ?? null;
    },
    cloudGoogleLogin: async () => {
      cancelled = false;
      await sleep(300);
      const url = `https://accounts.google.com/o/oauth2/v2/auth?client_id=mock&redirect_uri=http%3A%2F%2F127.0.0.1%3A51000&state=mock&scope=${"drive.file+".repeat(8)}`;
      listeners.forEach((listener) => listener({ url, opened: kind !== "nobrowser" }));
      // The browser answers by itself after a while, or an address is pasted.
      const answered = new Promise<void>((resolve) => {
        finishLogin = resolve;
        if (kind !== "nobrowser") setTimeout(resolve, 4000);
      });
      const stopped = new Promise<void>((_, reject) => {
        const timer = setInterval(() => {
          if (!cancelled) return;
          clearInterval(timer);
          reject(problem("cancelled", "cancelled"));
        }, 100);
        void answered.then(() => clearInterval(timer));
      });
      await Promise.race([answered, stopped]);
      setup = { ...setup, googleSignedIn: true };
    },
    cloudGooglePaste: async (address) => {
      if (!/^http:\/\/(127\.0\.0\.1|localhost):/.test(address.trim())) throw problem("pasteNotLoopback", "not this address");
      if (!/[?&](code|error)=/.test(address)) throw problem("pasteNoAnswer", "no answer in it");
      setTimeout(() => finishLogin?.(), 1200);
    },
    cloudGoogleLogout: async () => {
      const was = setup.googleSignedIn;
      setup = { ...setup, googleSignedIn: false };
      return was;
    },
    onGoogleSignIn: async (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    pickFile: async () => "C:\\Users\\Player\\Saved Games\\Mock Game\\save.dat",
    cancelJob: async () => {
      cancelled = true;
    },
  };
}
