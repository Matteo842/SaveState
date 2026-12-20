// ProfileCreationManager.tsx — what happens after a drop (3.x
// gui_components/profile_creation_manager.py and the messages of
// drop_event_logic.py / drag_drop_handler.py): the message for what was
// dropped, or the new profile for a dropped game; and the "New Profile..."
// button (3.x `NewProfileDialog` and `handle_new_profile`).
//
// The save-folder search is `service.detectSavePaths` (ss-detect). Then, as
// 3.x `on_detection_finished`: one folder is confirmed, several are chosen
// from a list, none (or "manual") opens the "Manual Save Path" dialog.

import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import type { DropArgs, DropView, EmulatorGameGroup, EmulatorGameView, ErrorView, GameRequest } from "../api/types";
import { asErrorView } from "../api/types";
import { tr } from "../common/i18n";
import { Dialog, type MessageOptions, yesNo } from "../dialogs/Dialog";
import { EmulatorGameSelectionDialog, translatedName } from "../dialogs/EmulatorSelectionDialog";
import { type PathChoice, SavePathSelectionDialog } from "./SavePathSelectionDialog";
import minecraftIcon from "@icons/minecraft.png";
import { Icon } from "./svg_icons";

/** Our own rich texts get user values (paths, names): escape them. */
function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

/** Python `str.capitalize()`. */
function capitalize(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1).toLowerCase();
}

/** "Manual Save Path for '{0}'": a text field with a folder button (3.x SavePathDialog). */
export function SavePathDialog({
  service,
  title,
  prompt,
  onDone,
}: {
  service: Service;
  title: string;
  prompt: string;
  onDone: (path: string | null) => void;
}) {
  const [path, setPath] = useState("");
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
        <button type="button" className="browse-button" onClick={() => void browse()}>
          <Icon name="openFolder" size={16} />
        </button>
      </div>
      <div className="dialog-buttons">
        <button type="button" className="save-button" onClick={() => onDone(path)}>
          OK
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}

/** "Confirm Automatic Path": one folder found, Cancel / No / Yes (3.x AutomaticPathConfirmationDialog). */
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
          <div>{tr("This path has been detected:")}</div>
          <div className="auto-path-path">{path}</div>
          <div>{tr("Do you want to use it for the profile '{0}'?", profileName)}</div>
        </div>
      </div>
      <div className="auto-path-buttons">
        <button type="button" className="danger-button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
        <span className="bottom-spacer" />
        <button type="button" onClick={() => onDone("no")}>
          {tr("No")}
        </button>
        <button type="button" ref={yes} className="save-button" onClick={() => onDone("yes")}>
          {tr("Yes")}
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
  onDone: (name: string | null) => void;
}) {
  const [name, setName] = useState("");
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const accept = async () => {
    try {
      onDone(await service.checkNewProfileName(name));
    } catch (error) {
      const problem = asErrorView(error);
      const typed = problem.details[0] ?? name;
      const warn = (title: string, text: string) => ask({ title, text, icon: "warning" });
      if (problem.code === "profileNameEmpty") {
        await warn(tr("Name Required"), tr("Please enter a profile name."));
      } else if (problem.code === "invalidProfileName") {
        await warn(
          tr("Invalid Name"),
          tr("The profile name '{0}' contains only invalid characters.\nPlease use letters, numbers, spaces, dashes, or underscores.", typed),
        );
      } else if (problem.code === "profileExists") {
        await warn(tr("Profile Exists"), tr("A profile named '{0}' already exists.", typed));
      } else {
        await ask({ title: tr("Error"), text: problem.message, icon: "critical" });
      }
      input.current?.focus();
      if (problem.code !== "profileNameEmpty") input.current?.select();
    }
  };
  return (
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
      {/* No Rust port of 3.x minecraft_utils yet: visible, not usable. */}
      <span className="minecraft-slot" title={`${tr("Browse your Minecraft worlds and auto-fill the profile name and save path")}\n${tr("Not Implemented")}`}>
        <button type="button" className="minecraft-button" disabled>
          <img src={minecraftIcon} alt="" width={16} height={16} />
          {tr("  Select from Minecraft World...")}
        </button>
      </span>
      <div className="dialog-buttons new-profile-buttons">
        <button type="button" className="save-button" onClick={() => void accept()}>
          OK
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}

export interface DropDeps {
  service: Service;
  ask: (options: MessageOptions) => Promise<string | null>;
  /** Shows a dialog; resolves with what it passes to `done`. */
  showDialog: <T>(make: (done: (value: T) => void) => ReactNode) => Promise<T>;
  setStatus: (text: string) => void;
  addLog: (line: string) => void;
  /** Reloads the table and selects the new profile. */
  created: (id: string) => Promise<void>;
}

/** The 3.x message for each drop code (ss-service `outcome_view`). */
async function showDropMessage(code: string, values: string[], deps: DropDeps) {
  const { ask, setStatus } = deps;
  const [a = "", b = ""] = values;
  switch (code) {
    case "steamInvalidUrl":
      setStatus(tr("Invalid Steam URL detected."));
      await ask({ title: tr("Invalid Steam URL"), text: tr("The provided Steam URL is not valid or could not be parsed."), icon: "warning" });
      return;
    case "steamGameNotInstalled":
      setStatus(tr("Steam game (AppID: {0}) not found or not installed.", a));
      await ask({
        title: tr("Steam Game Not Found"),
        text: tr(
          "<b>The Steam game with AppID {0} does not appear to be installed</b>, " +
            "or its details could not be retrieved from your Steam library.<br><br>" +
            "Please ensure the game is installed and that SaveState has correctly " +
            "identified your Steam installation.",
          escapeHtml(a),
        ),
        rich: true,
        icon: "warning",
      });
      return;
    case "unsupportedEmulator":
      await ask({
        title: tr("Emulator Recognized"),
        text: tr(
          "The emulator '{0}' is recognized but not yet supported by SaveState.\n\n" +
            "Support for new emulators is added regularly.",
          a,
        ),
        icon: "information",
      });
      return;
    case "unsupportedLauncher":
      await ask({
        title: tr("Launcher Recognized"),
        text: tr(
          "The launcher '{0}' is recognized but not yet supported by SaveState.\n\n" +
            "Games from this launcher can still be added manually or via shortcuts.\n" +
            "Direct launcher integration is added regularly.",
          a,
        ),
        icon: "information",
      });
      return;
    case "launcherLocked": {
      const name = a ? capitalize(a) : tr("Launcher");
      await ask({
        title: tr("{0} Library", name),
        text: tr(
          "Cannot read the {0} library because {0} is currently running.\n\n" +
            "The database file is locked:\n{1}\n\n" +
            "Please close {0} and try again.",
          name,
          b,
        ),
        icon: "warning",
      });
      return;
    }
    case "folderShortcutNotSupported":
      await ask({
        title: tr("Folder Shortcut Not Supported"),
        text: tr(
          "Shortcuts pointing to folders are not supported.\n\n" +
            "Please drag and drop the game's executable, its shortcut, or a launcher's .url file directly.",
        ),
        icon: "warning",
      });
      return;
    case "noExecutableInFolder":
      await ask({
        title: tr("No Executable Found"),
        text: tr(
          "The dropped folder does not contain any executable or shortcut.<br><br>" +
            "<b>To add a profile, drag and drop the game's or emulator's executable " +
            "(.exe) or its shortcut — not a save folder or other data directory.</b><br><br>" +
            "Folder:<br>{0}",
          escapeHtml(a),
        ),
        rich: true,
        icon: "warning",
      });
      setStatus(tr("No executable found in dropped folder."));
      return;
    case "noValidFiles":
      setStatus(tr("No valid game files found (emulators were filtered out)."));
      return;
    case "shortcutUnresolved":
      await ask({
        title: tr("Shortcut Error"),
        text: tr("Unable to resolve the shortcut path or the target file/folder does not exist:\n'{0}'", a || "N/A"),
        icon: "critical",
      });
      return;
    case "shortcutUnreadable":
      await ask({ title: tr("Shortcut Error"), text: tr("Unable to read the .lnk file:\n{0}", a), icon: "critical" });
      return;
    case "desktopExecMissing":
      await ask({
        title: tr("Desktop File Error"),
        text: tr("Unable to parse executable path from .desktop or the path doesn't exist:\n'{0}'", a || "N/A"),
        icon: "critical",
      });
      return;
    case "fileTypeNotSupported":
      await ask({
        title: tr("File Type Not Supported"),
        text: tr(
          "Only Windows shortcuts (.lnk), Linux desktop files (.desktop), Linux executables, or Steam links are supported.\n\n" +
            "The file '{0}' is not a valid shortcut or executable.",
          a,
        ),
        icon: "warning",
      });
      return;
    case "notALauncherLink":
      // New in 4.0 (ss-sources): a .url to a website is not a game.
      await ask({
        title: tr("Not A Launcher Link"),
        text: tr(
          "The file '{0}' links to a website, not to a game launcher.\n\n" +
            "Please drag and drop the game's shortcut, or a .url file created by a launcher (Steam, Epic, GOG...).",
          a,
        ),
        icon: "warning",
      });
      return;
    case "pathNotFound":
      await ask({ title: tr("Path Error"), text: tr("Dropped item or target ('{0}') is invalid/not found.", a || "N/A"), icon: "warning" });
      return;
    case "profileNameEmpty":
      await ask({
        title: tr("Profile Name Error"),
        text: tr("Unable to generate a valid profile name from the dragged shortcut."),
        icon: "warning",
      });
      return;
    case "emulatorNoGames": {
      // 3.x: "{0}" is the emulator key with a capital letter.
      const name = capitalize(a);
      await ask({
        title: tr("{0} Profiles", name),
        text: tr(
          "No game profiles were found for {0}.\n\n" +
            "This could be because:\n" +
            "- You haven't played any games yet\n" +
            "- The emulator is installed in a non-standard location\n" +
            "- The save files are stored in a custom location",
          name,
        ),
        icon: "warning",
      });
      return;
    }
    case "emulatorSavesNextToRoms":
      if (a === "melonds") {
        // melonDS saves next to the ROMs and remembers none of them: the
        // "no games" message until the ROM folder question exists.
        await showDropMessage("emulatorNoGames", values, deps);
        return;
      }
      if (a === "retroarch") {
        // RetroArch set to write saves next to the games (new in 4.0: 3.x
        // showed the old files of the saves folder instead).
        await ask({
          title: tr("RetroArch - Saves Stored Next to Games"),
          text: tr(
            "RetroArch was detected, but it is set to write save files next to your games.\n\n" +
              "SaveState does not search game folders, so it cannot find these saves.\n\n" +
              "To enable SaveState integration:\n" +
              "1. Open RetroArch\n" +
              "2. Go to Settings → Saving\n" +
              "3. Turn off 'Save File: Write to Content Directory'\n" +
              "4. Drag & drop RetroArch into SaveState again\n\n" +
              "New saves will then go to RetroArch's saves folder. Saves already next to your games stay there until you move them.",
          ),
          icon: "warning",
        });
        return;
      }
      // ares without a saves folder writes the saves next to the ROMs,
      // which are never scanned: the 3.x message asks to set the folder.
      await ask({
        title: tr("ares - Save Path Not Configured"),
        text: tr(
          "ares was detected, but no custom save path is configured.\n\n" +
            "When no custom path is set, ares stores saves alongside your ROM files, " +
            "making automatic detection impossible.\n\n" +
            "To enable SaveState integration:\n" +
            "1. Open ares\n" +
            "2. Go to Settings → Paths → Saves\n" +
            "3. Click 'Assign' and choose a dedicated folder\n" +
            "4. Drag & drop ares into SaveState again\n\n" +
            "After setting a custom path, ares will organize saves by system " +
            "and SaveState will be able to detect them automatically.",
        ),
        icon: "warning",
      });
      return;
    case "emulatorNotPorted":
      // Recognized, its games are not read by 4.0 yet.
      setStatus(tr("Not Implemented"));
      await ask({ title: tr("Emulator Recognized"), text: `${a}\n\n${tr("Not Implemented")}`, icon: "information" });
      return;
    default:
      // Launcher libraries and several files need the
      // save-folder search for each game: a later step.
      setStatus(tr("Not Implemented"));
      await ask({ title: "SaveState", text: tr("Not Implemented"), icon: "information" });
  }
}

/** The 3.x message for a refused new profile (validate_save_path and save). */
async function showCreateError(error: ErrorView, name: string, deps: DropDeps) {
  const detail = error.details[0] ?? "";
  const warn = (title: string, text: string) => deps.ask({ title, text, icon: "warning" });
  switch (error.code) {
    case "profileExists":
      await warn(tr("Error"), tr("A profile named '{0}' already exists.", name));
      return;
    case "pathEmpty":
      await warn(tr("Path Error"), tr("The path cannot be empty."));
      return;
    case "pathIsRoot":
      await warn(
        tr("Path Error"),
        tr("Cannot use a drive root ('{0}') as the save folder for '{1}'.\nPlease choose or create a specific subfolder.", detail, name),
      );
      return;
    case "pathNotFound":
      await warn(tr("Path Error"), tr("The specified path does not exist:\n'{0}'", detail));
      return;
    default:
      deps.addLog(`create profile: ${error.message}`);
      await deps.ask({ title: tr("Error"), text: tr("Unable to save the profiles file."), icon: "critical" });
  }
}

/** A dropped game: existing name, save-folder search, folder, profile. */
async function addDroppedGame(
  request: GameRequest,
  existing: "profile" | "group" | null,
  overlay: (text: string | null) => void,
  deps: DropDeps,
) {
  const { service, ask, setStatus } = deps;
  const name = request.profileName;
  overlay(null);
  if (existing === "group") {
    await ask({ title: tr("Error"), text: tr("A profile named '{0}' already exists.", name), icon: "warning" });
    return;
  }
  if (existing === "profile") {
    const answer = await ask({
      title: tr("Existing Profile"),
      text: tr("A profile named '{0}' already exists. Overwrite it?", name),
      icon: "question",
      buttons: yesNo(false),
    });
    if (answer !== "yes") {
      setStatus(tr("Profile creation cancelled."));
      return;
    }
  }

  setStatus(tr("Searching..."));
  overlay(tr("Searching..."));
  const detection = await service.detectSavePaths(request).finally(() => overlay(null));
  setStatus(tr("Path search completed."));

  // The folder the search found and the user accepted; null = enter it by hand.
  let chosen: string | null = null;
  if (detection.status === "interrupted") {
    setStatus(tr("Search interrupted."));
    return;
  }
  if (detection.status === "error") {
    if (detection.message === null) {
      setStatus(tr("Internal error during result handling."));
    } else {
      await ask({ title: tr("Path Search Error"), text: tr("Error during heuristic search: {0}", detection.message), icon: "critical" });
    }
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
      text: tr("Unable to automatically detect the save path for '{0}'.\nPlease enter it manually.", name),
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
    await ask({ title: tr("Path Error"), text: tr("The path cannot be empty."), icon: "warning" });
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
    await ask({ title: tr("Profile Created"), text: tr("Profile '{0}' successfully created.", name), icon: "information" });
    setStatus(tr("Profile '{0}' created.", name));
  } catch (error) {
    await showCreateError(asErrorView(error), name, deps);
  }
}

/** A dropped emulator: its game list, then one profile per picked game (3.x `_add_emulator_profiles`). */
async function addEmulatorGames(key: string, executable: string | null, games: EmulatorGameGroup[], deps: DropDeps) {
  const { service, setStatus } = deps;
  const picked = await deps.showDialog<EmulatorGameView[] | null>((done) => (
    <EmulatorGameSelectionDialog emulator={key} games={games} onDone={done} />
  ));
  if (picked === null) return;
  let result;
  try {
    // The profile name has the folder label as the user sees it (3.x).
    result = await service.createEmulatorProfiles({
      key,
      executable,
      games: picked.map((game) => ({ ...game, name: translatedName(game) })),
    });
  } catch (error) {
    deps.addLog(`emulator profiles: ${asErrorView(error).message}`);
    await deps.ask({ title: tr("Save Error"), text: tr("Failed to save the profiles. Check the log for details."), icon: "critical" });
    return;
  }
  const { added, skipped } = result;
  if (added.length === 0) {
    if (skipped > 0) setStatus(tr("No profiles added; skipped {0} existing profile(s).", skipped));
    return;
  }
  await deps.created(added[added.length - 1]);
  let status = tr("Added {0} emulator profile(s).", added.length);
  if (skipped > 0) status += tr(" Skipped {0} existing profile(s).", skipped);
  setStatus(status);
  deps.addLog(status);
}

/** One drop, from what was dropped to the message or the new profile. */
export async function handleDrop(drop: DropArgs, overlay: (text: string | null) => void, deps: DropDeps) {
  let view: DropView;
  try {
    view = await deps.service.identifyDrop(drop);
  } catch (error) {
    overlay(null);
    const problem = asErrorView(error);
    deps.addLog(`drop: ${problem.message}`);
    await deps.ask({ title: tr("Error"), text: problem.message, icon: "critical" });
    return;
  }
  if (view.kind === "ignored") return;
  if (view.kind === "message") {
    overlay(null);
    await showDropMessage(view.code, view.values, deps);
    return;
  }
  if (view.kind === "emulator") {
    overlay(null);
    await addEmulatorGames(view.key, view.executable, view.games, deps);
    return;
  }
  await addDroppedGame(view.request, view.existing, overlay, deps);
}

/** "New Profile..." (3.x `handle_new_profile`): name, then save folder, then the profile. */
export async function handleNewProfile(deps: DropDeps) {
  const { service, ask, setStatus } = deps;
  const name = await deps.showDialog<string | null>((done) => (
    <NewProfileDialog service={service} ask={ask} onDone={done} />
  ));
  if (name === null) return;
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
    await ask({ title: tr("Success"), text: tr("Profile '{0}' created and saved.", name), icon: "information" });
    setStatus(tr("Profile '{0}' created.", name));
  } catch (error) {
    await showCreateError(asErrorView(error), name, deps);
  }
}
