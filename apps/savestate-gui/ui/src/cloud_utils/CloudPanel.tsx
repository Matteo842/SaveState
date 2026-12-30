// CloudPanel.tsx — "Cloud Sync", in place of the whole Home (3.x
// cloud_panel.py `CloudSavePanel`): the service and its connection in one
// line, the list with what each profile is in words, and at the bottom what
// can be done with the ticked ones. The list shows this computer at once;
// the cloud side fills in when the server answers.

import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type ErrorView, type ProfileRow, type ProviderId } from "../api/types";
import { escapeHtml, plainText } from "../common/format";
import { tr } from "../common/i18n";
import { providerName } from "../common/notices";
import { deleteOrCancel, type MessageOptions, typedCharacter, yesNo } from "../dialogs/Dialog";
import { Icon, TrashIcon } from "../gui_components/svg_icons";
import { LineIcon } from "../gui_components/lineIcons";
import { cloudError, connectionLost } from "./cloudMessages";
import { CloudSettingsPanel } from "./CloudSettingsPanel";
import {
  checkedFolders,
  clickRow,
  type CloudRow,
  cloudRows,
  NO_TICKS,
  type RowState,
  type SortColumn,
  type SortOrder,
  sortRows,
  toggleAll,
} from "./cloudTable";
import { FtpConfigDialog } from "./FtpConfigDialog";
import { GitConfigDialog } from "./GitConfigDialog";
import { GoogleSignInDialog } from "./GoogleSignInDialog";
import { RommConfigDialog } from "./RommConfigDialog";
import { rommLinked } from "./rommLinks";
import { SmbConfigDialog } from "./SmbConfigDialog";
import type { Cloud } from "./useCloud";
import { WebdavConfigDialog } from "./WebdavConfigDialog";

const PROVIDERS: ProviderId[] = ["google_drive", "smb", "ftp", "webdav", "git", "romm"];
/** Between two "Refresh List" (3.x: 3 s, for the limits of Google). */
const REFRESH_PAUSE_S = 3;

interface Props {
  service: Service;
  cloud: Cloud;
  /** The rows of the Home: read again after every change of the backups. */
  profiles: ProfileRow[];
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

/** Texts shared with 3.x that carry a dot or a tag of their own. */
const bare = (text: string) => text.replace(/^●\s*/, "").replace(/<\/?h2>/g, "");

function stateText({ state, difference }: CloudRow): string {
  const up = difference?.toUpload ?? 0;
  const down = difference?.toDownload ?? 0;
  switch (state) {
    case "setup":
      return tr("To set up...");
    case "unlinked":
      return tr("Link to a game...");
    case "exchange":
      return tr("Upload {0}, download {1}", up, down);
    case "upload":
      return tr("To upload ({0})", up);
    case "download":
      return tr("To download ({0})", down);
    case "partial":
      return tr("Not all in the cloud");
    case "same":
      return tr("Up to date");
    case "both":
      return tr("Here and in the cloud");
    case "cloud":
      return tr("Only in the cloud");
    case "local":
      return tr("Only on this PC");
    case "offline":
      return tr("On this PC");
    case "empty":
      return tr("No Backups");
  }
}

/** Why the row says so: one line for each fact. */
function stateHint({ state, difference }: CloudRow): string | undefined {
  if (state === "setup") return tr("Choose where the saves of this game go on this PC");
  if (state === "unlinked") return tr("RomM keeps the backups with a game: choose which one");
  if (state === "offline") return tr("Connect to see what is in the cloud");
  if (state === "empty" || state === "cloud") return undefined;
  if (!difference) return state === "both" ? tr("Not compared: press \"Refresh List\".") : undefined;
  const { toUpload, toDownload, different, noRoom, held, leftOut, olderInCloud, unsure } = difference;
  const lines = [
    state === "same" && tr("The newest backups are the same here and in the cloud."),
    state !== "local" && toUpload > different && tr("Some backups of this PC are not in the cloud"),
    toDownload > 0 && tr("The cloud has backups newer than the ones of this PC."),
    different > 0 &&
      tr("Same name but another size: {0}. Upload replaces the one in the cloud, Download the one on this PC.", different),
    noRoom > 0 && tr("No room in the cloud for {0}: the storage limit of the cloud settings stops them.", noRoom),
    held > 0 && tr("Only on this PC: {0}. The limit per profile of the cloud settings keeps them out.", held),
    unsure > 0 && tr("Backups in the cloud that SaveState cannot compare: {0}", unsure),
    leftOut > 0 && tr("Older, only on this PC: {0}. The limit per profile of the cloud settings leaves them here.", leftOut),
    olderInCloud > 0 && tr("Older, only in the cloud: {0}", olderInCloud),
  ].filter(Boolean);
  return lines.join("\n") || undefined;
}

export function CloudPanel({ service, cloud, profiles, ask, addLog, setStatus, settingsOpen, onSettingsDone, onExit, covered }: Props) {
  const { setup, provider, connection, local, remote, needsSetup, transfer, signIn } = cloud;
  const [showAll, setShowAll] = useState(false);
  const [ticks, setTicks] = useState(NO_TICKS);
  const { checked } = ticks;
  const [order, setOrder] = useState<SortOrder | null>(null);
  const [filter, setFilter] = useState("");
  const [pause, setPause] = useState(0);
  const [config, setConfig] = useState<ProviderId | null>(null);
  const searchBox = useRef<HTMLInputElement>(null);
  const settingUp = useRef(false);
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

  // A backup was made (also an automatic one) or deleted: the numbers of
  // this computer again, against the cloud as it was listed.
  const seen = useRef(profiles);
  useEffect(() => {
    if (seen.current === profiles) return;
    seen.current = profiles;
    void calls.current.loadLocal();
  }, [profiles]);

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
      if (event.key === "Escape") setFilter("");
      if (!typedCharacter(event)) return;
      event.preventDefault();
      setFilter((now) => now + event.key);
      setTimeout(() => searchBox.current?.focus(), 0);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [typing]);

  const rows = useMemo(
    () => (local ? cloudRows(local, remote, { showAll, needsSetup, linked: rommLinked(setup) }) : []),
    [local, remote, showAll, needsSetup, setup],
  );
  const shown = useMemo(() => {
    const term = filter.trim().toLowerCase();
    const sorted = sortRows(rows, order);
    return term ? sorted.filter((row) => row.name.toLowerCase().includes(term) || row.key.toLowerCase().includes(term)) : sorted;
  }, [rows, order, filter]);

  const connected = connection === "on";
  const connecting = connection === "connecting";
  const busy = transfer !== null;
  const uploads = connected && !busy ? checkedFolders(rows, checked, "local") : [];
  const inCloud = connected && !busy ? checkedFolders(rows, checked, "cloud") : [];
  /** The ticked profiles; a group is its members. */
  const selected = busy ? 0 : rows.filter((row) => !row.isGroup && checked.has(row.key)).length;
  const google = provider === "google_drive";
  const noGoogle = google && setup !== null && !setup.googleAvailable;

  /** Where the backups go: a folder, a server; for Google nothing. */
  const place =
    setup &&
    {
      google_drive: "",
      smb: setup.smb.path,
      ftp: setup.ftp.host,
      webdav: setup.webdav.url,
      git: setup.git.repoPath,
      romm: setup.romm.url,
    }[provider];

  // ---- Connection --------------------------------------------------------
  const report = async (problem: ErrorView | null) => {
    if (!problem) return;
    const reason = cloudError(provider, problem);
    await ask({
      title: tr("Connection Failed"),
      text: place ? `${reason}\n\n${escapeHtml(place)}` : reason,
      rich: true,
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
        "<b>Log out from Google Drive?</b>\n\nThe saved sign-in is deleted from this computer: next time <b>you will have to sign in again</b>. The backups in the cloud stay.",
      ),
      rich: true,
      icon: "warning",
      buttons: yesNo(false),
    });
    if (answer !== "yes") return;
    try {
      const stored = await cloud.googleLogout();
      setStatus(stored ? tr("Logged out from Google Drive.") : tr("Logged out (no saved credentials found)."));
    } catch (error) {
      const problem = asErrorView(error);
      addLog(`Google Drive: ${problem.message}`);
      await ask({ title: tr("Logout Error"), text: cloudError(provider, problem), rich: true, icon: "critical" });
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
        ? `${tr("<b>The connection to {0} was lost.</b> Try connecting again.", providerName(provider))}\n\n${plainText(cloudError(provider, problem))}`
        : cloudError(provider, problem),
      rich: true,
      icon: "warning",
    });
  };

  // ---- Transfers ---------------------------------------------------------
  const start = async (kind: "upload" | "download" | "delete", folders: string[]) => {
    if (kind === "delete") {
      const answer = await ask({
        title: tr("Confirm Deletion"),
        text: tr(
          "<b>Delete the backups of {0} profile(s) from {1}?</b>\n\nThe backups on this computer stay. The ones in the cloud <b>cannot be recovered</b>.",
          folders.length,
          providerName(provider),
        ),
        rich: true,
        icon: "warning",
        buttons: deleteOrCancel(),
      });
      if (answer !== "yes") return;
    }
    setTicks(NO_TICKS);
    await cloud.transferNow(kind, folders);
  };

  /** The button of a row; a double click presses it twice. */
  const setUp = async (row: CloudRow) => {
    if (settingUp.current || busy) return;
    settingUp.current = true;
    try {
      if (row.needsSetup) await cloud.setUpFolder(row.key, true);
      else await cloud.linkRomm(row.key);
    } finally {
      settingUp.current = false;
    }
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

  const waiting = connecting || signIn !== null;
  let status = { look: "off", text: bare(tr("● Not Connected")) };
  if (noGoogle) status = { look: "off", text: bare(tr("● Not Available")) };
  else if (waiting) status = { look: "waiting", text: tr("Connecting...") };
  else if (connected) status = { look: "on", text: bare(tr("● Connected")) };
  // Disconnecting leaves the sign-in here, signing out deletes it.
  let detail = "";
  if (setup && !noGoogle) {
    if (google) detail = setup.googleSignedIn ? tr("Sign-in saved on this PC") : tr("No sign-in saved on this PC");
    else detail = place || tr("Not set up yet");
  }
  const ready = setup !== null && (google ? setup.googleSignedIn : setup.configured.includes(provider));
  const still = !setup || busy || waiting;

  const notes = [
    noGoogle && plainText(cloudError("google_drive", { code: "cloudNoGoogleClient", message: "", details: [] })),
    setup?.corruptCopy && tr("The cloud settings file was damaged: a copy is in {0}", setup.corruptCopy),
    setup?.lostPasswords.length &&
      tr("The saved password could not be read for: {0}. Type it again in the configuration window.", setup.lostPasswords.join(", ")),
  ].filter(Boolean);

  const sortBy = (column: SortColumn) =>
    setOrder((now) => ({ column, ascending: now?.column === column ? !now.ascending : true }));
  const header = (column: SortColumn, text: string, hint?: string) => (
    <th
      className={`cloud-col-${column}`}
      title={hint}
      aria-sort={order?.column === column ? (order.ascending ? "ascending" : "descending") : undefined}
    >
      <button type="button" className="cloud-sort" onClick={() => sortBy(column)}>
        {text}
        {order?.column === column && <span className="sort-mark">{order.ascending ? "▲" : "▼"}</span>}
      </button>
    </th>
  );
  const usable = shown.filter((row) => row.usable);
  const ticked = usable.filter((row) => checked.has(row.key)).length;
  const howMany = (...states: RowState[]) => rows.filter((row) => !row.isGroup && states.includes(row.state)).length;
  const summary = connected
    ? [
        howMany("upload", "exchange") > 0 && tr("To upload: {0}", howMany("upload", "exchange")),
        howMany("download", "exchange") > 0 && tr("To download: {0}", howMany("download", "exchange")),
        howMany("same") > 0 && tr("Up to date: {0}", howMany("same")),
        howMany("unlinked") > 0 && tr("Without a game: {0}", howMany("unlinked")),
        howMany("local") > 0 && tr("Only on this PC: {0}", howMany("local")),
        howMany("cloud") > 0 && tr("Only in the cloud: {0}", howMany("cloud")),
      ].filter((part) => part !== false)
    : [];
  const dialogProps = {
    service,
    ask,
    onSaved: (form: { autoConnect: boolean }) => void saved(form.autoConnect),
    onClose: () => setConfig(null),
  };

  return (
    <fieldset className="group panel-group cloud-panel">
      <legend>{tr("Cloud Sync")}</legend>
      <div className="cloud-line">
        <select
          className="combo cloud-provider"
          aria-label={tr("Cloud Storage")}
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
        <div className="cloud-words" role="status">
          <span className={`cloud-status ${status.look}`}>{status.text}</span>
          {detail && (
            <span className="cloud-place" title={place || undefined}>
              {detail}
            </span>
          )}
        </div>
        {!google && (
          <button
            type="button"
            className={`panel-button cloud-configure ${ready ? "" : "save-button"}`}
            title={tr("Configure the selected storage provider")}
            disabled={still}
            onClick={() => setConfig(provider)}
          >
            <LineIcon name="configure" />
            {tr("Configure...")}
          </button>
        )}
        {google && ready && (
          <button
            type="button"
            className="panel-button cloud-sign-out"
            disabled={still}
            title={tr("Delete saved credentials and logout from Google Drive")}
            onClick={() => void logout()}
          >
            <LineIcon name="signOut" />
            {tr("Sign out...")}
          </button>
        )}
        {connecting ? (
          <button type="button" className="panel-button" data-pad-first onClick={cloud.disconnect}>
            {tr("Cancel")}
          </button>
        ) : connected ? (
          <button type="button" className="panel-button cloud-disconnect" disabled={busy} onClick={cloud.disconnect}>
            <LineIcon name="disconnect" />
            {tr("Disconnect")}
          </button>
        ) : (
          (google || ready) && (
            <button
              type="button"
              className="panel-button save-button cloud-connect"
              data-pad-first
              disabled={still || noGoogle}
              onClick={() => void connect()}
            >
              <LineIcon name="connect" />
              {ready || noGoogle ? tr("Connect") : tr("Sign in...")}
            </button>
          )
        )}
      </div>
      {notes.map((note) => (
        <div key={String(note)} className="cloud-note">
          {note}
        </div>
      ))}

      <div className="cloud-tools">
        <label className="cloud-search">
          <LineIcon name="search" size={15} />
          <input
            ref={searchBox}
            className="text-input"
            value={filter}
            placeholder={tr("Search...")}
            aria-label={tr("Search...")}
            onChange={(event) => setFilter(event.target.value)}
          />
        </label>
        <label className="check-row" title={tr("Also the backup folders with nothing inside and no profile")}>
          <input type="checkbox" checked={showAll} onChange={(event) => setShowAll(event.target.checked)} />
          {tr("Show empty folders")}
        </label>
        <button type="button" className="panel-button cloud-refresh" data-pad-key="Start" disabled={pause > 0 || busy} onClick={() => void refresh()}>
          <LineIcon name="refresh" />
          {pause > 0 ? tr("Wait {0}s...", pause) : tr("Refresh List")}
        </button>
      </div>

      <div className="cloud-table">
        <table>
          <thead>
            <tr>
              <th className="cloud-col-select">
                <input
                  type="checkbox"
                  className="cloud-check"
                  aria-label={tr("Select All")}
                  title={tr("Select All")}
                  ref={(box) => {
                    if (box) box.indeterminate = ticked > 0 && ticked < usable.length;
                  }}
                  checked={ticked > 0 && ticked === usable.length}
                  disabled={busy || usable.length === 0}
                  onChange={() => setTicks({ ...NO_TICKS, checked: toggleAll(rows, checked, shown) })}
                />
              </th>
              {header("profile", tr("Profile"))}
              {header("state", tr("State"))}
              {header("local", tr("This PC"), tr("Backups on this PC"))}
              {header("cloud", tr("Cloud"), tr("Backups in the cloud"))}
            </tr>
          </thead>
          <tbody>
            {shown.map((row, index) => (
              <Row
                key={row.key}
                row={row}
                first={index === 0}
                checked={checked.has(row.key)}
                alone={ticked === 1}
                cloudSide={connected ? "known" : connecting ? "coming" : "unknown"}
                disabled={busy}
                onToggle={(shift) => setTicks(clickRow(rows, shown, ticks, row, shift))}
                onSetUp={() => void setUp(row)}
              />
            ))}
          </tbody>
        </table>
        {shown.length === 0 && (
          <div className="cloud-empty">{!local ? tr("Loading...") : rows.length > 0 ? tr("Nothing found") : tr("No Backups")}</div>
        )}
      </div>

      {/* One height for all three: the list never moves. */}
      <div className="panel-buttons set-buttons cloud-buttons">
        {transfer ? (
          <>
            <div className="cloud-transfer" role="status">
              <span className="cloud-transfer-words">
                <span>{transfer.cancelling ? tr("Cancelling operation...") : transfer.label}</span>
                <span>{transfer.percent}%</span>
              </span>
              <span className="usage-bar">
                <span className="usage-fill" style={{ width: `${transfer.percent}%` }} />
              </span>
            </div>
            <button type="button" className="panel-button" data-pad-first disabled={transfer.cancelling} onClick={cloud.cancelTransfer}>
              {tr("Cancel")}
            </button>
          </>
        ) : selected > 0 ? (
          <>
            <button type="button" className="cloud-selected" title={tr("Clear Selection")} onClick={() => setTicks(NO_TICKS)}>
              <LineIcon name="clear" size={14} />
              {tr("Selection: {0}", selected)}
            </button>
            <span className="panel-stretch" />
            {connected ? (
              <>
                <button type="button" className="panel-button" data-pad-key="X" disabled={uploads.length === 0} onClick={() => void start("upload", uploads)}>
                  <LineIcon name="send" />
                  {withCount(tr("Upload"), uploads.length)}
                </button>
                <button type="button" className="panel-button" data-pad-key="Y" disabled={inCloud.length === 0} onClick={() => void start("download", inCloud)}>
                  <LineIcon name="fetch" />
                  {withCount(tr("Download"), inCloud.length)}
                </button>
                {/* No letter of the controller: View/Select is the gear, always. */}
                <button
                  type="button"
                  className="panel-button danger-button"
                  disabled={inCloud.length === 0}
                  onClick={() => void start("delete", inCloud)}
                >
                  <TrashIcon size={16} />
                  {withCount(tr("Delete from cloud"), inCloud.length)}
                </button>
              </>
            ) : (
              <span className="cloud-summary">{tr("Connect to upload or download")}</span>
            )}
          </>
        ) : (
          <>
            <span className="cloud-summary" title={tr("Number of profiles")}>
              {summary.map((part, at) => (
                <Fragment key={part}>
                  {at > 0 && " "}
                  <span>{at < summary.length - 1 ? `${part}  ·` : part}</span>
                </Fragment>
              ))}
            </span>
            <span className="panel-stretch" />
          </>
        )}
        <button type="button" className="panel-button cloud-close" data-pad-key="B" onClick={onExit}>
          {tr("Close")}
        </button>
      </div>

      {setup && config === "smb" && <SmbConfigDialog {...dialogProps} initial={setup.smb} />}
      {setup && config === "ftp" && <FtpConfigDialog {...dialogProps} initial={setup.ftp} />}
      {setup && config === "webdav" && <WebdavConfigDialog {...dialogProps} initial={setup.webdav} />}
      {setup && config === "git" && <GitConfigDialog {...dialogProps} initial={setup.git} />}
      {setup && config === "romm" && <RommConfigDialog {...dialogProps} initial={setup.romm} />}
      {signIn && <GoogleSignInDialog service={service} address={signIn} onCancel={cloud.cancelSignIn} />}
    </fieldset>
  );
}

const withCount = (text: string, count: number) => (count > 0 ? `${text} (${count})` : text);

interface RowProps {
  row: CloudRow;
  /** The controller starts here. */
  first: boolean;
  checked: boolean;
  /** The only ticked row: its bar is under it, as in the Home. */
  alone: boolean;
  cloudSide: "known" | "coming" | "unknown";
  disabled: boolean;
  /** `shift`: all the rows from the last one clicked to this one. */
  onToggle: (shift: boolean) => void;
  onSetUp: () => void;
}

function Row({ row, first, checked, alone, cloudSide, disabled, onToggle, onSetUp }: RowProps) {
  const locked = disabled || !row.usable;
  const opens = row.needsSetup || row.linked !== null;
  const look = checked ? `selected ${alone ? "" : "multi"}` : "";
  const hint = row.usable ? stateHint(row) : tr("This system cannot use this folder name: it stays in the cloud.");
  const words = (
    <>
      <LineIcon name={row.state} size={18} />
      <span>{stateText(row)}</span>
    </>
  );
  return (
    <tr
      className={`cloud-row ${row.known ? "" : "unknown-row"} ${look}`}
      data-pad-double={opens || undefined}
      onClick={(event) => {
        if (!locked && !(event.target as HTMLElement).closest("input, button")) onToggle(event.shiftKey);
      }}
      onDoubleClick={(event) => {
        if (opens && !disabled && !(event.target as HTMLElement).closest("input")) onSetUp();
      }}
    >
      <td className="cloud-col-select">
        <input
          type="checkbox"
          className="cloud-check"
          aria-label={row.name}
          data-pad-first={first || undefined}
          checked={checked}
          disabled={locked}
          // The change of a check box comes from its click, which knows Shift.
          onChange={(event) => onToggle((event.nativeEvent as MouseEvent).shiftKey === true)}
        />
      </td>
      <td className="cloud-col-profile">
        <span className="cloud-name" title={row.name}>
          {row.favorite && <Icon name="star" size={15} />}
          {row.isGroup && <LineIcon name="group" />}
          <span>{row.name}</span>
          {row.linked && !row.needsSetup && (
            <button
              type="button"
              className="cloud-linked"
              title={tr("Linked to a game in RomM. Click to change it.")}
              aria-label={tr("Linked to a game in RomM. Click to change it.")}
              disabled={disabled}
              onClick={onSetUp}
            >
              <LineIcon name="unlinked" size={14} />
            </button>
          )}
        </span>
      </td>
      <td className="cloud-col-state" title={hint}>
        {row.needsSetup || row.state === "unlinked" ? (
          <button type="button" className={`cloud-state setup ${row.state}`} disabled={disabled} onClick={onSetUp}>
            {words}
          </button>
        ) : (
          <span className={`cloud-state ${row.state}`}>{words}</span>
        )}
      </td>
      <td className="cloud-col-local">{row.localFiles}</td>
      <td className="cloud-col-cloud">{cloudSide === "known" ? row.cloudFiles : cloudSide === "coming" ? "…" : "–"}</td>
    </tr>
  );
}
