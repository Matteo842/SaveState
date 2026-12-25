// ProfileCreationManager.tsx — what happens after a drop (3.x
// gui_components/profile_creation_manager.py and the messages of
// drop_event_logic.py / drag_drop_handler.py): the message for what was
// dropped, or the new profile for a dropped game; and the "New Profile..."
// button (3.x `NewProfileDialog` and `handle_new_profile`).
//
// The save-folder search is `service.detectSavePaths` (ss-detect). Then, as
// 3.x `on_detection_finished`: one folder is confirmed, several are chosen
// from a list, none (or "manual") opens the "Manual Save Path" dialog.
//
// Also "Manage Steam" (3.x gui_handlers.py, from handle_steam) and the
// "Manage Profiles" list: one flow for dropped files, a launcher's library
// and several Steam games.

import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import type {
  BatchProfile,
  BatchProfiles,
  BatchSaved,
  DropArgs,
  DropView,
  EmulatorDropView,
  EmulatorGameView,
  ErrorView,
  GameRequest,
  GamesDropView,
  MinecraftSourceView,
  MinecraftWorldView,
  RomFolderView,
  SteamAccountView,
  SteamGameRow,
} from "../api/types";
import { asErrorView } from "../api/types";
import { errorBox, errorLine, unknownProblem } from "../common/errors";
import { baseName, escapeHtml } from "../common/format";
import { tr } from "../common/i18n";
import { Dialog, type MessageIcon, type MessageOptions, Rich, yesNo } from "../dialogs/Dialog";
import { EmulatorGameSelectionDialog, otherName, translatedName } from "../dialogs/EmulatorSelectionDialog";
import { MinecraftDialog } from "../dialogs/MinecraftDialog";
import { SteamAccountDialog, SteamDialog } from "../dialogs/SteamDialog";
import { type GameWithFolder, type ListedGame, MultiProfilePage } from "./MultiProfileDialog";
import type { RunSearch } from "./SearchOverlay";
import { type PathChoice, samePath, SavePathSelectionDialog } from "./SavePathSelectionDialog";
import { GrassBlockGlyph, Icon } from "./svg_icons";

/** "Manual Save Path for '{0}'": a text field with a folder button (3.x SavePathDialog). */
export function SavePathDialog({
  service,
  title,
  prompt,
  initial = "",
  onDone,
}: {
  service: Service;
  title: string;
  prompt: string;
  /** The folder the profile has now. */
  initial?: string;
  onDone: (path: string | null) => void;
}) {
  const [path, setPath] = useState(initial);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const browse = async () => {
    const picked = await service.pickFolder(tr("Select Save Folder"), path.trim() || null).catch(() => null);
    if (picked) setPath(picked);
  };
  return (
    <Dialog title={title} onClose={() => onDone(null)} minWidth={500} className="save-path-dialog">
      <div className="save-path-prompt">{prompt}</div>
      <div className="dialog-row">
        <input
          ref={input}
          className="text-input save-path-input"
          value={path}
          onChange={(event) => setPath(event.target.value)}
          onKeyDown={(event) => {
            // preventDefault: else the same key also presses OK on the message that follows.
            if (event.key === "Enter") {
              event.preventDefault();
              onDone(path);
            }
          }}
        />
        <button type="button" onClick={() => void browse()}>
          <Icon name="openFolder" size={16} />
          {tr("Browse...")}
        </button>
      </div>
      <div className="dialog-buttons">
        <button type="button" className="save-button" onClick={() => onDone(path)}>
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}

/** "Confirm Automatic Path": one folder found, Yes / No / Cancel (3.x AutomaticPathConfirmationDialog). */
export function AutomaticPathConfirmationDialog({
  path,
  profileName,
  onDone,
}: {
  path: string;
  profileName: string;
  onDone: (answer: "yes" | "no" | null) => void;
}) {
  const yes = useRef<HTMLButtonElement>(null);
  useEffect(() => yes.current?.focus(), []);
  return (
    <Dialog title={tr("Confirm Automatic Path")} onClose={() => onDone(null)} minWidth={620} className="auto-path-dialog">
      <div className="auto-path-content">
        <div className="message-icon message-icon-question">?</div>
        <div className="auto-path-text">
          <Rich text={tr("<b>Are these the saves of '{0}'?</b>", escapeHtml(profileName))} />
          <div className="auto-path-path">{path}</div>
        </div>
      </div>
      <div className="dialog-buttons">
        <button type="button" ref={yes} className="save-button" onClick={() => onDone("yes")}>
          {tr("Yes")}
        </button>
        <button type="button" onClick={() => onDone("no")}>
          {tr("No")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}

/**
 * "New Profile": a name, or a Minecraft world (3.x NewProfileDialog). The
 * name is checked before the dialog closes, as 3.x `_on_accept`; on a
 * refusal the dialog stays open with the text selected.
 */
export function NewProfileDialog({
  service,
  ask,
  onDone,
}: {
  service: Service;
  ask: DropDeps["ask"];
  /** The typed name, the chosen Minecraft world, or null. */
  onDone: (answer: string | MinecraftWorldView | null) => void;
}) {
  const [name, setName] = useState("");
  const [worlds, setWorlds] = useState<MinecraftSourceView[] | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const accept = async () => {
    try {
      onDone(await service.checkNewProfileName(name));
    } catch (error) {
      const problem = asErrorView(error);
      const titles: Record<string, string> = {
        profileNameEmpty: tr("Name Required"),
        invalidProfileName: tr("Invalid Name"),
        profileExists: tr("Profile Exists"),
      };
      await ask({ title: titles[problem.code] ?? tr("Error"), text: errorBox(problem), rich: true, icon: "warning" });
      input.current?.focus();
      if (problem.code !== "profileNameEmpty") input.current?.select();
    }
  };
  const chooseWorld = async () => {
    try {
      const sources = await service.minecraftWorlds();
      if (sources.length > 0) {
        setWorlds(sources);
        return;
      }
      await ask({
        title: tr("Folder Not Found"),
        text: tr("<b>No Minecraft worlds were found.</b> Is Minecraft Java Edition or Prism Launcher installed?"),
        rich: true,
        icon: "warning",
      });
    } catch (error) {
      await ask({ title: tr("Error"), text: errorBox(asErrorView(error)), rich: true, icon: "critical" });
    }
    input.current?.focus();
  };
  const newProfile = (
    <Dialog title={tr("New Profile")} onClose={() => onDone(null)} minWidth={400} className="new-profile-dialog">
      <div>{tr("Enter a name for the new profile:")}</div>
      <input
        ref={input}
        className="text-input"
        value={name}
        placeholder={tr("Profile name...")}
        onChange={(event) => setName(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            void accept();
          }
        }}
      />
      <div className="or-separator">
        <span className="or-line" />
        <span className="or-text">{tr("  or  ")}</span>
        <span className="or-line" />
      </div>
      <span className="minecraft-slot" title={tr("Browse your Minecraft worlds and auto-fill the profile name and save path")}>
        <button type="button" className="minecraft-button" onClick={() => void chooseWorld()}>
          <GrassBlockGlyph size={16} />
          {tr("  Select from Minecraft World...").trim()}
        </button>
      </span>
      <div className="dialog-buttons new-profile-buttons">
        <button type="button" className="save-button" onClick={() => void accept()}>
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
  return (
    <>
      {newProfile}
      {worlds && (
        <MinecraftDialog
          sources={worlds}
          onDone={(world) => {
            setWorlds(null);
            if (world) onDone(world);
            else input.current?.focus();
          }}
        />
      )}
    </>
  );
}

export interface DropDeps {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** Shows a dialog; resolves with what it passes to `done`. */
  showDialog: <T>(make: (done: (value: T) => void) => ReactNode) => Promise<T>;
  /** The same in place of the Home; `name` is for the log. */
  showPage: <T>(name: string, make: (done: (value: T) => void) => ReactNode) => Promise<T>;
  /** "Searching..." over the window; null = the user stopped it. */
  search: RunSearch;
  /** The search of the "Manage Profiles" list runs: the bar at the bottom moves. */
  analyzing: (now: boolean) => void;
  setStatus: (text: string) => void;
  addLog: (line: string) => void;
  /** Reloads the table and selects the new profile. */
  created: (id: string) => Promise<void>;
}

interface DropMessage {
  title: string;
  /** With <b>; the values are escaped. */
  text: string;
  icon: MessageIcon;
}

/**
 * The message for each drop code (ss-service `outcome_view`), or null for a
 * code without its own words. errors.test.ts checks that every code of the
 * Rust sources is here.
 */
export function dropMessage(code: string, values: string[]): DropMessage | null {
  const [a = ""] = values.map(escapeHtml);
  switch (code) {
    case "steamInvalidUrl":
      return {
        title: tr("Invalid Steam URL"),
        text: tr("<b>This Steam link is not valid.</b> Drop the shortcut that Steam creates on the desktop."),
        icon: "warning",
      };
    case "steamGameNotInstalled":
      return {
        title: tr("Steam Game Not Found"),
        text: tr("<b>This Steam game is not installed</b> (AppID {0}), or SaveState did not find the right Steam folder.", a),
        icon: "warning",
      };
    case "unsupportedEmulator":
    case "emulatorNotPorted":
      return {
        title: tr("Emulator Recognized"),
        text: tr("<b>SaveState does not support {0} yet.</b> New emulators are added regularly.", a),
        icon: "information",
      };
    case "unsupportedLauncher":
      return {
        title: tr("Launcher Recognized"),
        text: tr("<b>SaveState cannot read the library of {0} yet.</b> You can drop the shortcuts of its games.", a),
        icon: "information",
      };
    case "launcherLocked":
      return {
        title: tr("{0} Library", values[0] ?? ""),
        text: tr("<b>Close {0}, then try again.</b> Its library cannot be read while it is open.", a),
        icon: "warning",
      };
    case "folderShortcutNotSupported":
      return {
        title: tr("Folder Shortcut Not Supported"),
        text: tr("<b>A shortcut to a folder cannot be used.</b> Drop the shortcut of the game."),
        icon: "warning",
      };
    case "noExecutableInFolder":
      return {
        title: tr("No Executable Found"),
        text: tr(
          "<b>There is no program and no shortcut in this folder.</b> Drop the shortcut of the game or emulator, not the folder of the saves.<br><br>{0}",
          a,
        ),
        icon: "warning",
      };
    case "noValidFiles":
      return {
        title: tr("No Executable Found"),
        text: tr("<b>There is no game among these files.</b> Emulators must be dropped one at a time."),
        icon: "warning",
      };
    case "shortcutUnresolved":
    case "desktopExecMissing":
      return {
        title: tr("Shortcut Error"),
        text: [tr("<b>The program that this shortcut starts was not found.</b>"), ...(a ? ["", a] : [])].join("<br>"),
        icon: "warning",
      };
    case "shortcutUnreadable":
      return {
        title: tr("Shortcut Error"),
        text: tr("<b>This shortcut cannot be read.</b> Make a new shortcut of the game and drop it."),
        icon: "warning",
      };
    case "fileTypeNotSupported":
      return {
        title: tr("File Type Not Supported"),
        text: tr("<b>'{0}' cannot be used: drop the shortcut of the game.</b> You find it on the desktop or in the Start menu, or you can make one.", a),
        icon: "warning",
      };
    case "notALauncherLink":
      // New in 4.0 (ss-sources): a .url to a website is not a game.
      return {
        title: tr("Not A Launcher Link"),
        text: tr(
          "<b>'{0}' opens a website, not a game.</b> Drop the shortcut of the game, or the link created by its launcher (Steam, Epic, GOG...).",
          a,
        ),
        icon: "warning",
      };
    case "ownShortcut": {
      // New in 4.0: 3.x searched the saves of SaveState itself.
      const more = values.length > 1;
      return {
        title: tr("Not a Game"),
        text: more
          ? [
              tr("<b>These shortcuts make a backup with SaveState: they are not games.</b> Drop the shortcuts of the games."),
              "",
              ...values.map((name) => `• ${escapeHtml(name)}`),
            ].join("<br>")
          : tr("<b>'{0}' makes a backup with SaveState: it is not a game.</b> Drop the shortcut of the game itself.", a),
        icon: "warning",
      };
    }
    case "pathNotFound":
      return {
        title: tr("Path Error"),
        text: [tr("<b>This file or folder was not found.</b>"), ...(a ? ["", a] : [])].join("<br>"),
        icon: "warning",
      };
    case "profileNameEmpty":
      return {
        title: tr("Profile Name Error"),
        text: tr('<b>SaveState cannot tell the name of this game.</b> Click "New Profile..." and write it.'),
        icon: "warning",
      };
    case "emulatorNoGames":
      return {
        title: tr("{0} Profiles", values[0] ?? ""),
        text: tr("<b>No saves of {0} were found.</b> Did you already save in a game? If you did, the saves may be in a folder that SaveState does not know.", a),
        icon: "warning",
      };
    case "libraryEmpty":
      return {
        title: tr("{0} Library", values[0] ?? ""),
        text: tr("<b>There are no games in the library of {0},</b> or it is in a folder that SaveState does not know.", a),
        icon: "warning",
      };
    default:
      return null;
  }
}

async function showDropMessage(code: string, values: string[], deps: DropDeps) {
  const message = dropMessage(code, values);
  if (!message) deps.addLog(`drop: unknown message ${code}: ${values.join(", ")}`);
  await deps.ask({ ...(message ?? { title: tr("Error"), text: unknownProblem(), icon: "critical" as const }), rich: true });
}

/** Why a new profile was refused. */
async function showCreateError(error: ErrorView, deps: DropDeps) {
  deps.addLog(`create profile: ${error.message}`);
  await deps.ask({ title: tr("Save Error"), text: errorBox(error), rich: true, icon: "warning" });
}

/** A search that did not work: what happened is in the log. */
async function showSearchError(deps: DropDeps, message: string | null) {
  deps.addLog(`search: ${message ?? "no reason given"}`);
  await deps.ask({
    title: tr("Path Search Error"),
    text: tr('<b>The search of the saves did not work.</b> You can add the game with "New Profile..." and choose its folder.'),
    rich: true,
    icon: "critical",
  });
}

/** A dropped game: existing name, save-folder search, folder, profile. */
async function addDroppedGame(
  request: GameRequest,
  existing: "profile" | "group" | null,
  deps: DropDeps,
) {
  const { service, ask, setStatus } = deps;
  const name = request.profileName;
  if (existing === "group") {
    await ask({ title: tr("Profile Exists"), text: errorBox({ code: "profileExists", details: [name] }), rich: true, icon: "warning" });
    return;
  }
  if (existing === "profile") {
    const answer = await ask({
      title: tr("Existing Profile"),
      text: tr("<b>A profile named '{0}' already exists. Change its save folder?</b> Its backups and settings stay.", escapeHtml(name)),
      rich: true,
      icon: "question",
      buttons: yesNo(false),
    });
    if (answer !== "yes") {
      setStatus(tr("Profile creation cancelled."));
      return;
    }
  }

  setStatus(tr("Searching..."));
  let detection;
  try {
    detection = await deps.search(name, () => service.detectSavePaths(request), true);
  } catch (error) {
    setStatus("");
    const problem = asErrorView(error);
    if (problem.code === "busy") await ask({ title: tr("Operation in Progress"), text: errorBox(problem), rich: true, icon: "warning" });
    else await showSearchError(deps, problem.message);
    return;
  }

  // The folder the search found and the user accepted; null = enter it by hand.
  let chosen: string | null = null;
  if (detection === null || detection.status === "interrupted") {
    setStatus(tr("Search interrupted."));
    return;
  }
  setStatus(tr("Path search completed."));
  if (detection.status === "error") {
    await showSearchError(deps, detection.message);
    return;
  }
  if (detection.status === "found" && detection.paths.length === 1) {
    const path = detection.paths[0].path;
    const answer = await deps.showDialog<"yes" | "no" | null>((done) => (
      <AutomaticPathConfirmationDialog path={path} profileName={name} onDone={done} />
    ));
    if (answer === null) {
      setStatus(tr("Profile creation cancelled."));
      return;
    }
    if (answer === "yes") chosen = path;
  } else if (detection.status === "found" && detection.paths.length > 1) {
    const paths = detection.paths;
    const choice = await deps.showDialog<PathChoice>((done) => (
      <SavePathSelectionDialog paths={paths} profileName={name} onDone={done} />
    ));
    if (choice === null) {
      setStatus(tr("Profile creation cancelled."));
      return;
    }
    if (choice !== "manual") chosen = choice;
  } else {
    await ask({
      title: tr("Path Not Detected"),
      text: tr("<b>The saves of '{0}' were not found: choose their folder yourself</b> in the next window.", escapeHtml(name)),
      rich: true,
      icon: "information",
    });
  }

  const typed =
    chosen ??
    (await deps.showDialog<string | null>((done) => (
      <SavePathDialog
        service={service}
        title={tr("Manual Save Path for '{0}'", name)}
        prompt={tr("Insert the FULL path for the profile's saves:\n'{0}'", name)}
        onDone={done}
      />
    )));
  if (typed === null) {
    setStatus(tr("Profile creation cancelled."));
    return;
  }
  if (!typed.trim()) {
    await ask({ title: tr("Path Error"), text: errorBox({ code: "pathEmpty" }), rich: true, icon: "warning" });
    setStatus(tr("Profile creation cancelled (empty path)."));
    return;
  }
  try {
    const id = await service.createProfile({
      name,
      path: typed,
      executable: request.executable,
      installDir: request.installDir,
      overwrite: existing === "profile",
    });
    await deps.created(id);
    setStatus(tr("Profile '{0}' created.", name));
  } catch (error) {
    await showCreateError(asErrorView(error), deps);
  }
}

/** A dropped emulator: its game list, then one profile per picked game (3.x `_add_emulator_profiles`). */
async function addEmulatorGames(view: EmulatorDropView, deps: DropDeps) {
  const { service, setStatus } = deps;
  const { key, executable, games } = view;
  const picked = await deps.showDialog<EmulatorGameView[] | null | "romFolder" | "forget">((done) => (
    <EmulatorGameSelectionDialog
      emulator={key}
      name={view.name}
      games={games}
      onDone={done}
      romFolder={
        view.asksRomFolder
          ? { current: view.romFolder, change: () => done("romFolder"), forget: () => done("forget") }
          : undefined
      }
    />
  ));
  if (picked === null) return;
  if (picked === "forget") {
    await forgetRomFolder(view, deps);
    return;
  }
  if (picked === "romFolder") {
    // "Change ROM Folder...": straight to the folder picker.
    await chooseRomFolder(
      { kind: "romFolder", key, name: view.name, executable, target: view.target, searched: view.romFolder },
      deps,
      true,
    );
    return;
  }
  let result;
  try {
    // The profile name has the folder label as the user sees it (3.x).
    result = await service.createEmulatorProfiles({
      key,
      executable,
      games: picked.map((game) => ({ ...game, name: translatedName(game), otherName: otherName(game) })),
    });
  } catch (error) {
    deps.addLog(`emulator profiles: ${asErrorView(error).message}`);
    await deps.ask({ title: tr("Save Error"), text: errorBox(asErrorView(error)), rich: true, icon: "critical" });
    return;
  }
  const { added, joined, skipped } = result;
  if (joined.length > 0) {
    // The profile made earlier stays: only its list of saves grew.
    if (added.length === 0) await deps.created(joined[0].id);
    await deps.ask({
      title: tr("Saves Added to a Profile"),
      text: tr(
        "<b>New saves were added to profiles you already have: make a backup of them now.</b><br><br>{0}",
        joined.map((profile) => `• ${escapeHtml(profile.name)}`).join("<br>"),
      ),
      rich: true,
      icon: "information",
    });
  }
  if (added.length === 0) {
    if (joined.length > 0) return;
    if (skipped > 0) setStatus(tr("No profiles added; skipped {0} existing profile(s).", skipped));
    return;
  }
  await deps.created(added[added.length - 1]);
  let status = tr("Added {0} emulator profile(s).", added.length);
  if (skipped > 0) status += tr(" Skipped {0} existing profile(s).", skipped);
  setStatus(status);
  deps.addLog(status);
}

/** "Forget" next to the ROM folder: then what the next drop shows without it. */
async function forgetRomFolder({ key, name, target }: EmulatorDropView, deps: DropDeps) {
  const { service, setStatus } = deps;
  setStatus(tr("Searching..."));
  let next: DropView | null;
  try {
    next = await deps.search(name, () => service.forgetRomFolder({ key, target }));
  } catch (error) {
    setStatus("");
    const problem = asErrorView(error);
    deps.addLog(`forget the rom folder: ${problem.message}`);
    await deps.ask({ title: tr("Save Error"), text: errorBox(problem), rich: true, icon: "critical" });
    return;
  }
  if (next === null) {
    setStatus(tr("Search interrupted."));
    return;
  }
  setStatus(tr("The ROM folder of {0} was forgotten.", name));
  await showEmulatorView(next, deps);
}

/** The answer about an emulator: its games, the question or a message. */
async function showEmulatorView(view: DropView, deps: DropDeps) {
  if (view.kind === "emulator") await addEmulatorGames(view, deps);
  else if (view.kind === "romFolder") await chooseRomFolder(view, deps);
  else if (view.kind === "message") await showDropMessage(view.code, view.values, deps);
}

/** How to stop saving next to the ROMs in the emulator itself (kept from the 4.0 ares and RetroArch messages). */
function romFolderTip(key: string): string | null {
  if (key === "ares") {
    return tr("Tip: you can also set a saves folder in ares (Settings → Paths → Saves). SaveState then finds the saves without a ROM folder.");
  }
  if (key === "retroarch") {
    return tr(
      "Tip: you can also turn off 'Save File: Write to Content Directory' in RetroArch (Settings → Saving). New saves then go to RetroArch's saves folder, which SaveState finds on its own.",
    );
  }
  return null;
}

/**
 * An emulator that saves next to the ROMs, none found: ask for the ROM
 * folder (new in 4.0: one question with the tip, then the folder picker),
 * read it, and show its games; with no saves there, ask again. `direct`:
 * open the picker without the question ("Change ROM Folder...").
 */
async function chooseRomFolder(
  first: RomFolderView,
  deps: DropDeps,
  direct = false,
) {
  const { service, ask, setStatus } = deps;
  let view = first;
  let skipQuestion = direct;
  for (;;) {
    if (!skipQuestion) {
      const emulator = escapeHtml(view.name);
      const lines = view.searched
        ? [tr("<b>No saves of {0} are in this ROM folder. Choose another one?</b><br><br>{1}", emulator, escapeHtml(view.searched))]
        : [
            tr(
              "<b>Where are your ROMs of {0}?</b> Choose their folder: this emulator saves next to them.<br><br>" +
                "SaveState reads the folder and two levels of subfolders, and remembers it.",
              emulator,
            ),
          ];
      const tip = romFolderTip(view.key);
      if (tip) lines.push(escapeHtml(tip));
      const answer = await ask({
        title: tr("{0} - ROM Folder", view.name),
        text: lines.join("<br><br>"),
        rich: true,
        icon: view.searched ? "warning" : "question",
        buttons: [
          { id: "ok", label: tr("Choose ROM Folder..."), isDefault: true },
          { id: "cancel", label: tr("Cancel"), reject: true },
        ],
      });
      if (answer !== "ok") {
        setStatus(tr("Profile creation cancelled."));
        return;
      }
    }
    skipQuestion = false;
    const folder = await service.pickFolder(tr("Select {0} ROMs Folder", view.name), view.searched).catch(() => null);
    if (!folder) {
      setStatus(tr("Profile creation cancelled."));
      return;
    }
    setStatus(tr("Searching..."));
    const request = { key: view.key, target: view.target, folder };
    let next: DropView | null;
    try {
      next = await deps.search(folder, () => service.emulatorRomFolder(request));
    } catch (error) {
      setStatus("");
      const problem = asErrorView(error);
      deps.addLog(`rom folder: ${problem.message}`);
      await ask({ title: tr("Path Search Error"), text: errorBox(problem), rich: true, icon: "warning" });
      return;
    }
    if (next === null) {
      setStatus(tr("Search interrupted."));
      return;
    }
    setStatus(tr("Path search completed."));
    if (next.kind === "romFolder") {
      view = next;
      continue;
    }
    await showEmulatorView(next, deps);
    return;
  }
}

/** Each profile that was not saved, with the reason and its folder. */
export function notSavedLines(failed: BatchSaved["failed"]): string[] {
  return failed.map(({ name, error }) => {
    const [path] = error.details;
    return `• ${escapeHtml(name)}: ${escapeHtml(errorLine(error))}${path ? `<br>${escapeHtml(path)}` : ""}`;
  });
}

/**
 * Saves the profiles of the "Manage Profiles" list, all in one write.
 * Returns what was saved, or null (said to the user) when nothing was.
 */
async function saveBatch(batch: BatchProfiles, deps: DropDeps): Promise<BatchSaved | null> {
  let saved: BatchSaved;
  try {
    saved = await deps.service.createProfiles(batch);
  } catch (error) {
    deps.addLog(`create profiles: ${asErrorView(error).message}`);
    await deps.ask({ title: tr("Save Error"), text: errorBox(asErrorView(error)), rich: true, icon: "critical" });
    return null;
  }
  if (saved.failed.length > 0) {
    await deps.ask({
      title: tr("Save Error"),
      text: [tr("<b>These profiles were not saved,</b> because their folder cannot be used:"), "", ...notSavedLines(saved.failed)].join("<br>"),
      rich: true,
      icon: "warning",
    });
  }
  const last = saved.added.at(-1) ?? saved.updated.at(-1);
  if (!last) return null;
  await deps.created(last.id);
  return saved;
}

function newBatchProfile({ game, folder, executable, installDir }: GameWithFolder): BatchProfile {
  return { name: game.name, path: folder, executable, installDir, replaces: null };
}

/** Several dropped files, or the library of a launcher. */
async function addListedGames(view: GamesDropView, deps: DropDeps) {
  const { service, ask, setStatus } = deps;
  const games: ListedGame[] = view.items.map((item, id) => ({ id, appId: null, ...item }));
  const save = async (ready: GameWithFolder[]) => {
    const saved = await saveBatch({ profiles: ready.map(newBatchProfile), cleanNames: true }, deps);
    if (!saved) return false;
    const count = saved.added.length;
    setStatus(view.launcher ? tr("Added {0} profiles from {1}", count, view.launcher) : tr("Added {0} profile(s).", count));
    return true;
  };
  const added = await deps.showPage<boolean>("games to add", (done) => (
    <MultiProfilePage
      service={service}
      ask={ask}
      onSearching={deps.analyzing}
      source={{ kind: "items" }}
      launcher={view.launcher}
      games={games}
      save={save}
      onDone={done}
    />
  ));
  if (!added) setStatus(tr("Profile creation cancelled."));
}

/** The world gives the name and the folder of the new profile. */
async function addMinecraftWorld(world: MinecraftWorldView, deps: DropDeps) {
  const name = world.worldName || world.folderName;
  const profile = { name, path: world.path, executable: null, installDir: null, replaces: null };
  const saved = await saveBatch({ profiles: [profile], cleanNames: false }, deps);
  if (!saved) return;
  // A name already used became "Name (2)".
  deps.setStatus(tr("Profile '{0}' created.", saved.added[0].name));
}

/** "Manage Steam": the window, the account, then one game or several. */
export async function handleSteam(deps: DropDeps) {
  const { service, ask, setStatus } = deps;
  const games = await deps.showDialog<SteamGameRow[] | null>((done) => <SteamDialog service={service} ask={ask} onDone={done} />);
  if (!games || games.length === 0) return;
  const accounts = await service.steamAccounts().catch((error): SteamAccountView[] => {
    deps.addLog(`steam accounts: ${asErrorView(error).message}`);
    return [];
  });
  let account: string | null = accounts[0]?.id ?? null;
  if (accounts.length > 1) {
    account = await deps.showDialog<string | null>((done) => (
      <SteamAccountDialog accounts={accounts} games={games.length} onDone={done} />
    ));
    if (account === null) {
      setStatus(
        games.length > 1
          ? tr("Batch configuration cancelled (no Steam profile selected).")
          : tr("Configuration cancelled (no Steam profile selected)."),
      );
      return;
    }
  }
  if (games.length === 1) await configureSteamGame(games[0], account, deps);
  else await addSteamGames(games, account, deps);
}

/** One Steam game: its saves, the folder, then the profile (new, or the one it already has). */
async function configureSteamGame(game: SteamGameRow, account: string | null, deps: DropDeps) {
  const { service, ask, setStatus } = deps;
  const { existing } = game;
  const cancelled = () => setStatus(tr("Profile configuration cancelled or failed."));
  setStatus(tr("Searching for path for '{0}'...", game.name));
  let detection;
  try {
    detection = await deps.search(game.name, () => service.searchSteamGame(game.appId, account), true);
  } catch (error) {
    setStatus("");
    const problem = asErrorView(error);
    if (problem.code === "steamGameNotInstalled") await showDropMessage(problem.code, problem.details, deps);
    else await ask({ title: tr("Path Search Error"), text: errorBox(problem), rich: true, icon: "critical" });
    return;
  }
  if (detection === null || detection.status === "interrupted") {
    setStatus(tr("Search interrupted."));
    return;
  }
  if (detection.status === "error") {
    await showSearchError(deps, detection.message);
    cancelled();
    return;
  }

  // null = enter it by hand.
  let chosen: string | null = null;
  if (detection.status === "found") {
    const { paths } = detection;
    const choice = await deps.showDialog<PathChoice>((done) => (
      <SavePathSelectionDialog paths={paths} profileName={game.name} current={existing?.path} onDone={done} />
    ));
    if (choice === null) {
      cancelled();
      return;
    }
    if (choice !== "manual") chosen = choice;
  } else if (existing) {
    const answer = await ask({
      title: tr("No New Path Found"),
      text: tr("<b>No other save folder was found. Keep the one of the profile?</b><br><br>{0}", escapeHtml(existing.path)),
      rich: true,
      icon: "question",
      buttons: [
        { id: "yes", label: tr("Yes"), isDefault: true },
        { id: "no", label: tr("No") },
        { id: "cancel", label: tr("Cancel"), reject: true },
      ],
    });
    if (answer === "yes") chosen = existing.path;
    else if (answer !== "no") {
      cancelled();
      return;
    }
  } else {
    await ask({
      title: tr("Path Not Found"),
      text: tr("<b>The saves of '{0}' were not found: choose their folder yourself</b> in the next window.", escapeHtml(game.name)),
      rich: true,
      icon: "information",
    });
  }
  const path =
    chosen ??
    (await deps.showDialog<string | null>((done) => (
      <SavePathDialog
        service={service}
        title={tr("Manual Path")}
        prompt={tr("Enter the FULL path to the save game folder for '{0}':", game.name)}
        initial={existing?.path}
        onDone={done}
      />
    )));
  if (path === null) {
    cancelled();
    return;
  }
  // The profile it has keeps its name, id, backups and settings.
  const name = existing?.name ?? game.name;
  try {
    const id = await service.createProfile({
      name,
      path,
      executable: null,
      installDir: game.installDir,
      overwrite: existing !== null,
    });
    await deps.created(id);
    setStatus(tr("Profile '{0}' configured.", name));
  } catch (error) {
    await showCreateError(asErrorView(error), deps);
    cancelled();
  }
}

/** Steam games whose profile has another save folder than the one just found. */
export function profilesToChange(ready: GameWithFolder[]): GameWithFolder[] {
  return ready.filter(({ game, folder }) => game.existing !== null && !samePath(game.existing.path, folder));
}

/** Several Steam games: the "Manage Profiles" list. */
async function addSteamGames(picked: SteamGameRow[], account: string | null, deps: DropDeps) {
  const { service, ask, setStatus } = deps;
  const games: ListedGame[] = picked.map(({ name, installDir, appId, existing }, id) => ({ id, name, path: installDir, appId, existing }));
  const save = async (ready: GameWithFolder[]) => {
    const changed = profilesToChange(ready);
    let updateThem = true;
    if (changed.length > 0) {
      // An existing profile never changes without a word (3.x replaced it).
      const onlyThese = ready.every(({ game }) => game.existing !== null);
      const answer = await ask({
        title: tr("Existing Profile"),
        text: [
          tr("<b>These games already have a profile with another save folder. Use the new folder?</b>"),
          "",
          ...changed.map(({ game }) => `• ${escapeHtml(game.existing?.name ?? game.name)}`),
          "",
          tr("Their backups and settings stay."),
        ].join("<br>"),
        rich: true,
        icon: "question",
        buttons: [
          { id: "yes", label: tr("Yes") },
          ...(onlyThese ? [] : [{ id: "no", label: tr("No, only add the new ones"), isDefault: true }]),
          { id: "cancel", label: tr("Cancel"), reject: true, isDefault: onlyThese },
        ],
      });
      if (answer !== "yes" && answer !== "no") return false;
      updateThem = answer === "yes";
    }
    const profiles = ready
      .filter(({ game }) => game.existing === null || updateThem)
      .map((one) => ({ ...newBatchProfile(one), replaces: one.game.existing?.name ?? null }));
    const saved = await saveBatch({ profiles, cleanNames: false }, deps);
    if (!saved) return false;
    const lines: string[] = [];
    if (saved.added.length === 1) lines.push(tr("Profile '{0}' created.", saved.added[0].name));
    else if (saved.added.length > 1) lines.push(tr("{0} profiles created successfully.", saved.added.length));
    if (saved.updated.length > 0) lines.push(tr("Existing profiles updated: {0}.", saved.updated.length));
    setStatus(lines.join(" "));
    return true;
  };
  const added = await deps.showPage<boolean>("games to add", (done) => (
    <MultiProfilePage
      service={service}
      ask={ask}
      onSearching={deps.analyzing}
      source={{ kind: "steam", account }}
      launcher={null}
      games={games}
      save={save}
      onDone={done}
    />
  ));
  if (!added) setStatus(tr("Profile configuration cancelled or failed."));
}

/** One drop, from what was dropped to the message or the new profile. */
export async function handleDrop(drop: DropArgs, deps: DropDeps) {
  let view: DropView | null;
  try {
    view = await deps.search(baseName(drop.paths[0] ?? drop.uris[0] ?? "a drop"), () => deps.service.identifyDrop(drop));
  } catch (error) {
    const problem = asErrorView(error);
    deps.addLog(`drop: ${problem.message}`);
    await deps.ask({ title: tr("Error"), text: errorBox(problem), rich: true, icon: "critical" });
    return;
  }
  if (view === null) {
    deps.setStatus(tr("Search interrupted."));
    return;
  }
  if (view.kind === "ignored") return;
  if (view.kind === "message") {
    await showDropMessage(view.code, view.values, deps);
    return;
  }
  if (view.kind === "emulator") {
    await addEmulatorGames(view, deps);
    return;
  }
  if (view.kind === "romFolder") {
    await chooseRomFolder(view, deps);
    return;
  }
  if (view.kind === "games") {
    await addListedGames(view, deps);
    return;
  }
  await addDroppedGame(view.request, view.existing, deps);
}

/** "New Profile..." (3.x `handle_new_profile`): name, then save folder, then the profile. */
export async function handleNewProfile(deps: DropDeps) {
  const { service, ask, setStatus } = deps;
  const name = await deps.showDialog<string | MinecraftWorldView | null>((done) => (
    <NewProfileDialog service={service} ask={ask} onDone={done} />
  ));
  if (name === null) return;
  if (typeof name !== "string") {
    await addMinecraftWorld(name, deps);
    return;
  }
  const path = await deps.showDialog<string | null>((done) => (
    <SavePathDialog
      service={service}
      title={tr("Save Path for '{0}'", name)}
      prompt={tr("Now enter the FULL path for the profile's saves:\n'{0}'", name)}
      onDone={done}
    />
  ));
  if (path === null) return;
  try {
    const id = await service.createProfile({ name, path, executable: null, installDir: null, overwrite: false });
    await deps.created(id);
    setStatus(tr("Profile '{0}' created.", name));
  } catch (error) {
    await showCreateError(asErrorView(error), deps);
  }
}
