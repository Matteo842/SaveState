// CloudPanel.tsx — "Cloud Save Manager", in place of the whole Home (3.x
// cloud_panel.py `CloudSavePanel`): the provider row, the connection, the
// table with the two sides, and the transfers. The table shows this
// computer at once; the cloud side fills in when the server answers.

import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type ErrorView, type ProviderId } from "../api/types";
import { tr, trn } from "../common/i18n";
import { providerName } from "../common/notices";
import { type MessageOptions, yesNo } from "../dialogs/Dialog";
import { Icon, TrashIcon } from "../gui_components/svg_icons";
import { cloudError, connectionLost } from "./cloudMessages";
import { CloudSettingsPanel } from "./CloudSettingsPanel";
import {
  checkedFolders,
  type CloudRow,
  cloudRows,
  type SortColumn,
  type SortOrder,
  sortRows,
  toggleRow,
} from "./cloudTable";
import { FtpConfigDialog } from "./FtpConfigDialog";
import { GitConfigDialog } from "./GitConfigDialog";
import { GoogleSignInDialog } from "./GoogleSignInDialog";
import { SmbConfigDialog } from "./SmbConfigDialog";
import type { Cloud } from "./useCloud";
import { WebdavConfigDialog } from "./WebdavConfigDialog";

const PROVIDERS: ProviderId[] = ["google_drive", "smb", "ftp", "webdav", "git"];
/** Between two "Refresh List" (3.x: 3 s, for the limits of Google). */
const REFRESH_PAUSE_S = 3;

interface Props {
  service: Service;
  cloud: Cloud;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  setStatus: (text: string) => void;
  /** The gear of the title bar shows the cloud settings here. */
  settingsOpen: boolean;
  onSettingsDone: () => void;
  onExit: () => void;
  /** A dialog of the window is open: typing is not for the search field. */
  covered: boolean;
}

function connectLabel(provider: ProviderId): string {
  switch (provider) {
    case "google_drive":
      return tr("Connect to Google Drive");
    case "smb":
      return tr("Connect to Network Folder");
    case "ftp":
      return tr("Connect to FTP Server");
    case "webdav":
      return tr("Connect to WebDAV");
    case "git":
      return tr("Connect to Git");
  }
}

export function CloudPanel({ service, cloud, ask, addLog, setStatus, settingsOpen, onSettingsDone, onExit, covered }: Props) {
  const { setup, provider, connection, local, remote, needsSetup, transfer, signIn } = cloud;
  const [showAll, setShowAll] = useState(false);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [order, setOrder] = useState<SortOrder | null>(null);
  const [filter, setFilter] = useState<string | null>(null);
  const [pause, setPause] = useState(0);
  const [config, setConfig] = useState<ProviderId | null>(null);
  const searchBox = useRef<HTMLInputElement>(null);
  const calls = useRef(cloud);
  useEffect(() => {
    calls.current = cloud;
  });

  // Opening: the forms, this computer, and the cloud again if connected.
  // Leaving stops a sign-in that waits, not a transfer.
  useEffect(() => {
    void calls.current.loadSetup();
    void calls.current.refresh();
    return () => {
      if (calls.current.signIn) calls.current.cancelSignIn();
    };
  }, []);

  useEffect(() => {
    if (pause === 0) return;
    const timer = setTimeout(() => setPause(pause - 1), 1000);
    return () => clearTimeout(timer);
  }, [pause]);

  // Typing anywhere in the panel searches (3.x keyPressEvent).
  const typing = !settingsOpen && !config && !signIn && !covered;
  useEffect(() => {
    if (!typing) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setFilter(null);
      const field = event.target instanceof HTMLElement && event.target.closest("input:not([type=checkbox]), select, textarea");
      if (field || event.ctrlKey || event.metaKey || event.altKey || event.key.length !== 1 || event.key === " ") return;
      event.preventDefault();
      setFilter((now) => (now ?? "") + event.key);
      setTimeout(() => searchBox.current?.focus(), 0);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [typing]);

  const rows = useMemo(() => (local ? cloudRows(local, remote, { showAll, needsSetup }) : []), [local, remote, showAll, needsSetup]);
  const shown = useMemo(() => {
    const term = (filter ?? "").trim().toLowerCase();
    const sorted = sortRows(rows, order);
    return term ? sorted.filter((row) => row.name.toLowerCase().includes(term) || row.key.toLowerCase().includes(term)) : sorted;
  }, [rows, order, filter]);

  const connected = connection === "on";
  const connecting = connection === "connecting";
  const busy = transfer !== null;
  const uploads = connected && !busy ? checkedFolders(rows, checked, "local") : [];
  const inCloud = connected && !busy ? checkedFolders(rows, checked, "cloud") : [];
  const google = provider === "google_drive";
  const noGoogle = google && setup !== null && !setup.googleAvailable;

  // ---- Connection --------------------------------------------------------
  const report = async (problem: ErrorView | null) => {
    if (!problem) return;
    const place = setup && { google_drive: "", smb: setup.smb.path, ftp: setup.ftp.host, webdav: setup.webdav.url, git: setup.git.repoPath }[provider];
    const reason = cloudError(provider, problem);
    await ask({
      title: tr("Connection Failed"),
      text: place ? `${tr("Could not connect to:\n{0}", place)}\n\n${reason}` : reason,
      icon: "warning",
    });
    // The answer is in the form: show it.
    if (!google && ["cloudNotConfigured", "cloudMissingPassword"].includes(problem.code)) setConfig(provider);
  };

  const connect = async () => {
    if (!setup) return;
    if (google) {
      if (noGoogle) return;
      const problem = setup.googleSignedIn ? await cloud.connect() : await cloud.googleSignIn();
      // The saved sign-in is not valid any more: a new one, at once.
      if (setup.googleSignedIn && problem && ["cloudLoginNeeded", "cloudLoginFailed"].includes(problem.code)) {
        await report(await cloud.googleSignIn());
      } else {
        await report(problem);
      }
      return;
    }
    if (!setup.configured.includes(provider)) {
      setConfig(provider);
      return;
    }
    await report(await cloud.connect());
  };

  const logout = async () => {
    const answer = await ask({
      title: tr("Confirm Logout"),
      text: tr(
        "Are you sure you want to logout from Google Drive?\n\nThis will delete your saved credentials and you will need to\nre-authenticate next time you connect.\n\nThis action cannot be undone!",
      ),
      icon: "warning",
      buttons: yesNo(false),
    });
    if (answer !== "yes") return;
    try {
      const stored = await cloud.googleLogout();
      await ask({
        title: stored ? tr("Logout Successful") : tr("Logout Complete"),
        text: stored
          ? tr("You have been logged out successfully.\n\nYour saved credentials have been deleted.")
          : tr("Logged out (no saved credentials found)."),
        icon: "information",
      });
    } catch (error) {
      const problem = asErrorView(error);
      addLog(`Google Drive: ${problem.message}`);
      await ask({ title: tr("Logout Error"), text: tr("An error occurred during logout:\n{0}", problem.message), icon: "critical" });
    }
  };

  const refresh = async () => {
    setPause(REFRESH_PAUSE_S);
    const problem = await cloud.refresh();
    if (!problem) return;
    // `cloud.refresh` is already back to "Not Connected" for these.
    const lost = connectionLost(problem.code);
    await ask({
      title: lost ? tr("Connection Lost") : tr("Refresh Error"),
      text: lost
        ? `${tr("The connection to {0} was lost or is no longer accessible.\n\nYou can try connecting again.", providerName(provider))}\n\n${cloudError(provider, problem)}`
        : tr("Could not refresh cloud status:\n{0}", cloudError(provider, problem)),
      icon: "warning",
    });
  };

  // ---- Transfers ---------------------------------------------------------
  const start = async (kind: "upload" | "download" | "delete", folders: string[]) => {
    if (kind === "delete") {
      const answer = await ask({
        title: tr("Confirm Deletion"),
        text: tr(
          "Are you sure you want to delete {0} backup(s) from {1}?\n\nThis action cannot be undone!",
          folders.length,
          providerName(provider),
        ),
        icon: "warning",
        buttons: yesNo(false),
      });
      if (answer !== "yes") return;
    }
    setChecked(new Set());
    await cloud.transferNow(kind, folders, true);
  };

  const saved = async (wantsConnection: boolean) => {
    setConfig(null);
    setStatus(tr("Settings saved."));
    // The connection was made with the old values.
    cloud.disconnect();
    await cloud.loadSetup();
    if (wantsConnection) await report(await cloud.connect());
  };

  if (settingsOpen) {
    return <CloudSettingsPanel {...{ service, cloud, ask, addLog, setStatus }} onDone={onSettingsDone} />;
  }

  const status = noGoogle ? (
    <span className="cloud-status off">{tr("● Not Available")}</span>
  ) : connecting || signIn ? (
    <span className="cloud-status waiting">● {tr("Connecting...")}</span>
  ) : connected ? (
    <span className="cloud-status on">{tr("● Connected")}</span>
  ) : (
    <span className="cloud-status off">{tr("● Not Connected")}</span>
  );

  const connectButton = connecting ? (
    <button type="button" className="panel-button" onClick={cloud.disconnect}>
      {tr("Cancel")}
    </button>
  ) : google && connected ? (
    <button
      type="button"
      className="panel-button"
      disabled={busy}
      title={tr("Delete saved credentials and logout from Google Drive")}
      onClick={() => void logout()}
    >
      {tr("Logout")}
    </button>
  ) : (
    (google || !connected) && (
      <button type="button" className="panel-button" disabled={!setup || noGoogle || busy || signIn !== null} onClick={() => void connect()}>
        {connectLabel(provider)}
      </button>
    )
  );

  const notes = [
    noGoogle && cloudError("google_drive", { code: "cloudNoGoogleClient", message: "", details: [] }),
    setup?.corruptCopy && tr("The cloud settings file was damaged: a copy is in {0}", setup.corruptCopy),
    setup?.lostPasswords.length &&
      tr("The saved password could not be read for: {0}. Type it again in the configuration window.", setup.lostPasswords.join(", ")),
  ].filter(Boolean);

  const sortBy = (column: SortColumn) =>
    setOrder((now) => ({ column, ascending: now?.column === column ? !now.ascending : true }));
  const header = (column: SortColumn, text: string) => (
    <th
      className={`cloud-col-${column}`}
      aria-sort={order?.column === column ? (order.ascending ? "ascending" : "descending") : undefined}
      onClick={() => sortBy(column)}
    >
      {text}
      {order?.column === column && <span className="sort-mark">{order.ascending ? "▲" : "▼"}</span>}
    </th>
  );
  const dialogProps = {
    service,
    ask,
    onSaved: (form: { autoConnect: boolean }) => void saved(form.autoConnect),
    onClose: () => setConfig(null),
  };

  return (
    <div className="panel-group cloud-panel">
      <div className="cloud-top">
        <h2>{tr("<h2>Cloud Save Manager</h2>").replace(/<\/?h2>/g, "")}</h2>
        {status}
      </div>
      <div className="cloud-description">
        {tr("Sync your save backups to cloud storage or network folders. Select backups to upload or download.")}
      </div>
      <div className="cloud-toolbar">
        <select
          className="combo cloud-provider"
          value={provider}
          disabled={!setup || busy || signIn !== null}
          onChange={(event) => void cloud.setProvider(event.target.value as ProviderId)}
        >
          {PROVIDERS.map((id) => (
            <option key={id} value={id}>
              {providerName(id)}
            </option>
          ))}
        </select>
        <span title={google ? tr("Google Drive uses OAuth authentication") : tr("Configure the selected storage provider")}>
          <button
            type="button"
            className="panel-button cloud-configure"
            aria-label={tr("Configure the selected storage provider")}
            disabled={google || !setup || busy}
            onClick={() => setConfig(provider)}
          >
            <Icon name="configure" size={16} />
          </button>
        </span>
        {connectButton}
        {(google || connected) && (
          <button type="button" className="panel-button" disabled={!connected || busy} onClick={cloud.disconnect}>
            {tr("Disconnect")}
          </button>
        )}
        <span className="panel-stretch" />
        <label className="check-row" title={tr("When enabled, shows all backup folders even if they don't match any profile")}>
          <input type="checkbox" checked={showAll} onChange={(event) => setShowAll(event.target.checked)} />
          {tr("Show all backups")}
        </label>
      </div>
      {notes.map((note) => (
        <div key={String(note)} className="cloud-note">
          {note}
        </div>
      ))}

      <fieldset className="group cloud-list-group">
        <legend>{tr("Available Backups")}</legend>
        <div className="cloud-table">
          <table>
            <thead>
              <tr>
                <th className="cloud-col-select">{tr("Select")}</th>
                {header("state", tr("State"))}
                {header("profile", tr("Profile"))}
                {header("local", tr("Local Status"))}
                {header("cloud", tr("Cloud Status"))}
              </tr>
            </thead>
            <tbody>
              {shown.map((row) => (
                <Row
                  key={row.key}
                  row={row}
                  checked={checked.has(row.key)}
                  waiting={connecting}
                  disabled={busy}
                  onToggle={() => setChecked(toggleRow(rows, checked, row))}
                  onSetUp={() => void cloud.setUpFolder(row.key, true)}
                />
              ))}
            </tbody>
          </table>
          {shown.length === 0 && <div className="cloud-empty">{local ? tr("No Backups") : tr("Loading...")}</div>}
        </div>
      </fieldset>

      <div className="cloud-buttons">
        {filter === null ? (
          <button type="button" className="panel-button" data-pad-key="Start" disabled={pause > 0 || busy} onClick={() => void refresh()}>
            {pause > 0 ? tr("Wait {0}s...", pause) : tr("Refresh List")}
          </button>
        ) : (
          <input
            ref={searchBox}
            className="text-input cloud-search"
            value={filter}
            placeholder={tr("Type to filter backups...")}
            onChange={(event) => setFilter(event.target.value || null)}
            onKeyDown={(event) => event.key === "Escape" && setFilter(null)}
          />
        )}
        <span className="panel-stretch" />
        <button type="button" className="panel-button" data-pad-key="X" disabled={uploads.length === 0} onClick={() => void start("upload", uploads)}>
          {tr("Upload Selected")}
        </button>
        <button type="button" className="panel-button" data-pad-key="Y" disabled={inCloud.length === 0} onClick={() => void start("download", inCloud)}>
          {tr("Download Selected")}
        </button>
        {transfer ? (
          <button type="button" className="panel-button danger-button" disabled={transfer.cancelling} onClick={cloud.cancelTransfer}>
            {tr("Cancel Operation")}
          </button>
        ) : (
          <button
            type="button"
            className="panel-button danger-button"
            data-pad-key="View/Select"
            disabled={inCloud.length === 0}
            onClick={() => void start("delete", inCloud)}
          >
            <TrashIcon size={16} />
            {tr("Delete Selected from Cloud")}
          </button>
        )}
        <button type="button" className="panel-button cloud-exit" data-pad-key="B" title={tr("Exit Cloud Panel")} aria-label={tr("Exit Cloud Panel")} onClick={onExit}>
          <Icon name="exit" size={32} />
        </button>
      </div>

      {setup && config === "smb" && <SmbConfigDialog {...dialogProps} initial={setup.smb} />}
      {setup && config === "ftp" && <FtpConfigDialog {...dialogProps} initial={setup.ftp} />}
      {setup && config === "webdav" && <WebdavConfigDialog {...dialogProps} initial={setup.webdav} />}
      {setup && config === "git" && <GitConfigDialog {...dialogProps} initial={setup.git} />}
      {signIn && <GoogleSignInDialog service={service} address={signIn} onCancel={cloud.cancelSignIn} />}
    </div>
  );
}

interface RowProps {
  row: CloudRow;
  checked: boolean;
  /** The cloud side is still coming. */
  waiting: boolean;
  disabled: boolean;
  onToggle: () => void;
  onSetUp: () => void;
}

function stateIcon(row: CloudRow): ReactNode {
  if (row.hasLocal && row.hasCloud) return <span title={tr("Available locally and in cloud")}><Icon name="cloudLocal" size={28} /></span>;
  if (row.hasLocal) return <span title={tr("Available locally only")}><Icon name="local" size={28} /></span>;
  if (row.hasCloud) return <span title={tr("Available in cloud only")}><Icon name="cloud" size={28} /></span>;
  return <span title={tr("Unknown state")}>?</span>;
}

function Row({ row, checked, waiting, disabled, onToggle, onSetUp }: RowProps) {
  const kind = row.isGroup ? "group-row" : row.needsSetup ? "setup-row" : row.known ? "" : "unknown-row";
  let tooltip: string | undefined;
  if (row.needsSetup) tooltip = tr("Double-click to choose a local Save Path");
  else if (!row.usable) tooltip = tr("This system cannot use this folder name: it stays in the cloud.");
  return (
    <tr className={kind} data-pad-double={row.needsSetup || undefined} onDoubleClick={() => row.needsSetup && !disabled && onSetUp()}>
      <td className="cloud-col-select" onDoubleClick={(event) => event.stopPropagation()}>
        <input
          type="checkbox"
          className="cloud-check"
          aria-label={row.name}
          checked={checked}
          disabled={disabled || !row.usable}
          onChange={onToggle}
        />
      </td>
      <td className="cloud-col-state">{stateIcon(row)}</td>
      <td className="cloud-col-profile" title={tooltip}>
        <span className="cloud-name">
          {row.isGroup ? "📁 " : row.favorite ? "★ " : ""}
          {row.name}
          {row.needsSetup && tr(" (Needs setup)")}
        </span>
      </td>
      <td className="cloud-col-local">{row.hasLocal ? trn("{0} file", "{0} files", row.localFiles) : tr("Not local")}</td>
      <td className="cloud-col-cloud">{waiting ? "…" : row.hasCloud ? trn("{0} file", "{0} files", row.cloudFiles) : tr("Not synced")}</td>
    </tr>
  );
}
