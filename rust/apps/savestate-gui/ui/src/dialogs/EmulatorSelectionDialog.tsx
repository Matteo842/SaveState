// EmulatorSelectionDialog.tsx — the game list of a dropped emulator (3.x
// dialogs/emulator_selection_dialog.py, EmulatorGameSelectionDialog).
//
// Two pages in the same dialog, as 3.x: the games (one or more), then, for
// each picked game with saves in more than one folder, which folder to use.
// The rows, their order and the place of each folder come from Rust
// (`ss_emulators::list`): never two with the same text. Here only the texts
// and the selection.
// RetroArch and ares have one more page before these (3.x
// retroarch_dialog.py, ares_dialog.py): the core or the console, then only
// its games. Resolves with one save per picked game, or null.

import { useEffect, useMemo, useRef, useState } from "react";
import type { EmulatorGameGroup, EmulatorGameView, EmulatorPlace } from "../api/types";
import { escapeHtml, pathParts } from "../common/format";
import { tr } from "../common/i18n";
import { BackGlyph, CloseGlyph } from "../gui_components/svg_icons";
import { Dialog } from "./Dialog";

/** `datetime.fromtimestamp(t).strftime("%Y-%m-%d %H:%M")`. */
function localDate(seconds: number): string {
  const date = new Date(seconds * 1000);
  const two = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} ${two(date.getHours())}:${two(date.getMinutes())}`;
}

/** The folder label in a profile name, as 3.x wrote it: yuzu and Citron translated, the Eden family's in English. */
export function folderLabel(label: string): string {
  switch (label) {
    case "Yuzu Folder":
      return tr("Yuzu Folder");
    case "Citron Folder":
      return tr("Citron Folder");
    default: {
      // Two PS3 or PS4 users with the same game (ss-emulators `users.rs`).
      const user = /^user (\d+)$/.exec(label);
      return user ? tr("user {0}", user[1]) : label;
    }
  }
}

/** A row of the list: the game, with its user when that tells two rows apart. */
export function rowName(game: EmulatorGameGroup): string {
  const name = gameName(game);
  return game.options.length > 1 ? tr("{0}   ({1} folders)", name, game.options.length) : name;
}

/** The game of a row, with "(user 2)" translated. */
function gameName(game: EmulatorGameGroup): string {
  const same = game.options.find((option) => option.name === game.name);
  return same ? translatedName(same) : game.name;
}

/** The name of a save as 3.x wrote it, with the translated folder label (also the profile name). */
export function translatedName(game: EmulatorGameView): string {
  const suffix = ` (${game.label})`;
  if (game.label && game.name.endsWith(suffix)) {
    return `${game.name.slice(0, -suffix.length)} (${folderLabel(game.label)})`;
  }
  return game.name;
}

/** Which folder it is: "Citra Folder", "New ShadPS4 folder", a memory card file. */
function placeName(place: EmulatorPlace): string {
  switch (place.kind) {
    case "emulator":
      return tr("{0} Folder", place.name);
    case "newer":
      return tr("New {0} folder", place.name);
    case "older":
      return tr("Old {0} folder", place.name);
    case "named":
      return place.name;
  }
}

/** What tells it from another folder of the same name: the profile, the user, the folder on the disk. */
function placeDetails(place: EmulatorPlace, folder: string | null): string[] {
  const out = [];
  if (place.profile !== null) out.push(tr("profile {0}", place.profile));
  if (place.user !== null) out.push(tr("user {0}", place.user));
  if (folder !== null) out.push(folder);
  return out;
}

/** One text per folder of a game (the options are already newest first): where it is and its last save. */
export function folderChoiceTexts(options: EmulatorGameView[]): string[] {
  return options.map((option, index) => {
    const { place } = option;
    let text = place ? [placeName(place), ...placeDetails(place, place.folder)].join(" · ") : folderLabel(option.label);
    if (option.lastSaved !== null && option.lastSaved > 0) {
      const date = localDate(option.lastSaved);
      text += index === 0 ? tr(" — Latest — last saved {0}", date) : tr(" — last saved {0}", date);
    } else {
      text += tr(" — no save files");
    }
    return text;
  });
}

/**
 * The profile name when the game has a profile for another of its folders:
 * the name with the place, or "" when the name says it already.
 */
export function otherName(game: EmulatorGameView): string {
  const { place } = game;
  if (!place) return "";
  const name = translatedName(game);
  const said = game.name.endsWith(` (${game.label})`) && game.label === `${place.name} Folder`;
  // A path is no name: only its last folder.
  const folder = place.folder?.split(/[\\/]/).filter(Boolean).at(-1) ?? null;
  const parts = [...(said ? [] : [placeName(place)]), ...placeDetails(place, folder)];
  return parts.length > 0 ? `${name} (${parts.join(", ")})` : "";
}

/** "Add Game" / "Add {0} Games". */
function addText(count: number): string {
  return count === 1 ? tr("Add Game") : tr("Add {0} Games", count);
}

interface Props {
  /** The emulator key. */
  emulator: string;
  /** Its name, for the user (3.x wrote the key: "Select yuzu Game"). */
  name: string;
  games: EmulatorGameGroup[];
  onDone: (picked: EmulatorGameView[] | null) => void;
  /** The emulator can save next to the ROMs: a button to choose the ROM
   *  folder (`current`: the one remembered and read), one to forget it. */
  romFolder?: { current: string | null; change: () => void; forget: () => void };
}

/** A core of RetroArch or a console of ares, with its games. */
export interface GamePage {
  name: string;
  games: EmulatorGameGroup[];
  /** How many saves it has (a game can have more than one). */
  saves: number;
}

/** RetroArch's own name for saves that are not sorted by core. */
const UNSORTED = "RetroArch";

/** The pages by name, the unsorted saves last; empty for the other emulators. */
export function gamePages(games: EmulatorGameGroup[]): GamePage[] {
  const pages = new Map<string, GamePage>();
  for (const game of games) {
    if (game.page === null) continue;
    const page = pages.get(game.page) ?? { name: game.page, games: [], saves: 0 };
    page.games.push(game);
    page.saves += game.options.length;
    pages.set(game.page, page);
  }
  const last = (page: GamePage) => Number(page.name === UNSORTED);
  return [...pages.values()].sort((a, b) => last(a) - last(b) || a.name.localeCompare(b.name));
}

function pageName(page: GamePage): string {
  return page.name === UNSORTED ? tr("Unsorted saves") : page.name;
}

/** The words that differ between RetroArch (cores) and ares (consoles). */
function pageTexts(emulator: string) {
  return emulator === "ares"
    ? {
        title: tr("ares - Select System & Game"),
        pages: tr("Select a console with detected saves:"),
        games: tr("Select one or more games/profiles for the chosen system:"),
      }
    : {
        title: tr("RetroArch Setup"),
        pages: tr("Select a RetroArch core with detected saves:"),
        games: tr("Select one or more games/profiles for the chosen core:"),
      };
}

/** The games of a dropped emulator, with the page of cores or consoles when it has one. */
export function EmulatorGameSelectionDialog(props: Props) {
  const { emulator, games, onDone, romFolder } = props;
  const pages = useMemo(() => gamePages(games), [games]);
  const [row, setRow] = useState(0);
  const [open, setOpen] = useState(false);
  if (pages.length === 0) return <GameListDialog {...props} />;
  const texts = pageTexts(emulator);
  if (open) {
    return (
      <GameListDialog
        {...props}
        games={pages[row].games}
        chosen={{ title: texts.title, prompt: texts.games, name: pageName(pages[row]), back: () => setOpen(false) }}
      />
    );
  }
  return (
    <PageListDialog
      title={texts.title}
      prompt={texts.pages}
      pages={pages}
      row={row}
      onRow={setRow}
      onNext={() => setOpen(true)}
      onCancel={() => onDone(null)}
      romFolder={romFolder}
    />
  );
}

function RomFolderButton({ romFolder }: Pick<Props, "romFolder">) {
  if (!romFolder) return null;
  return (
    <button type="button" onClick={romFolder.change}>
      {tr("Change ROM Folder...")}
    </button>
  );
}

/** Under the list: the ROM folder read at every drop, and "Forget". */
function RomFolderLine({ romFolder }: Pick<Props, "romFolder">) {
  if (!romFolder?.current) return null;
  // "ROM folder: " comes from the translation, the path is drawn apart: its
  // beginning is what gets shorter.
  const [before, after = ""] = tr("ROM folder: {0}").split("{0}");
  const [head, tail] = pathParts(romFolder.current);
  return (
    <div className="emu-rom-folder">
      <span className="emu-rom-label">{before}</span>
      <span className="emu-rom-path" title={romFolder.current}>
        <span className="path-head">{head}</span>
        <span className="path-tail">{tail + after}</span>
      </span>
      <button type="button" className="small-button" title={tr("SaveState stops reading this folder. No file is deleted.")} onClick={romFolder.forget}>
        <CloseGlyph size={10} />
        {tr("Forget")}
      </button>
    </div>
  );
}

/** To the page before; B of the controller too, while Esc closes the window. */
function BackButton({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" data-pad-key="B" onClick={onClick}>
      <BackGlyph size={14} />
      {tr("Back")}
    </button>
  );
}

/** First page of RetroArch and ares: one core or console. */
function PageListDialog({
  title,
  prompt,
  pages,
  row,
  onRow,
  onNext,
  onCancel,
  romFolder,
}: {
  title: string;
  prompt: string;
  pages: GamePage[];
  row: number;
  onRow: (row: number) => void;
  onNext: () => void;
  onCancel: () => void;
} & Pick<Props, "romFolder">) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => list.current?.focus(), []);
  const onKey = (event: React.KeyboardEvent) => {
    if (event.key === "Enter") onNext();
    else if (event.key === "ArrowDown") onRow(Math.min(pages.length - 1, row + 1));
    else if (event.key === "ArrowUp") onRow(Math.max(0, row - 1));
    else return;
    event.preventDefault();
  };
  return (
    <Dialog title={title} onClose={onCancel} minWidth={520} className="emulator-dialog">
      <div className="dialog-label">{prompt}</div>
      <div ref={list} className="list-box emu-list" tabIndex={0} role="listbox" onKeyDown={onKey}>
        {pages.map((page, index) => (
          <div
            key={page.name}
            role="option"
            aria-selected={index === row}
            className={`list-item emu-item ${index === row ? "selected" : ""}`}
            onClick={() => onRow(index)}
            onDoubleClick={onNext}
          >
            <span className="item-text">{page.saves === 1 ? tr("{0} ({1} save)", pageName(page), 1) : tr("{0} ({1} saves)", pageName(page), page.saves)}</span>
          </div>
        ))}
      </div>
      <RomFolderLine romFolder={romFolder} />
      <div className="dialog-buttons">
        <RomFolderButton romFolder={romFolder} />
        <button type="button" className="save-button" onClick={onNext}>
          {tr("Next")}
        </button>
        <button type="button" onClick={onCancel}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}

interface GameListProps extends Props {
  /** The core or console these games belong to. */
  chosen?: { title: string; prompt: string; name: string; back: () => void };
}

function GameListDialog({ name, games, onDone, romFolder, chosen: listPage }: GameListProps) {
  // Game page: selected rows (indexes into games), and the row shift-clicks start from.
  const [selected, setSelected] = useState<number[]>(games.length > 0 ? [0] : []);
  const [anchor, setAnchor] = useState(0);
  // Folder page: the picked games, those with several folders, which one is shown.
  const [page, setPage] = useState<0 | 1>(0);
  const [picked, setPicked] = useState<number[]>([]);
  const [multi, setMulti] = useState<number[]>([]);
  const [step, setStep] = useState(0);
  const [chosen, setChosen] = useState<Map<number, number>>(new Map());
  const [folder, setFolder] = useState<number | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const selectAll = useRef<HTMLInputElement>(null);

  // Each page starts with the keyboard on its list.
  useEffect(() => {
    if (page === 0 || page === 1) list.current?.focus();
  }, [page]);

  const inOrder = (rows: number[]) => [...rows].sort((a, b) => a - b);
  const allSelected = games.length > 0 && selected.length === games.length;
  useEffect(() => {
    if (selectAll.current) selectAll.current.indeterminate = selected.length > 0 && !allSelected;
  }, [selected, allSelected]);

  const showStep = (next: number, groups: number[], memory: Map<number, number>) => {
    setStep(next);
    setFolder(memory.get(groups[next]) ?? 0);
    setPage(1);
  };

  /** The folder chosen on the folder page, kept for its game. */
  const remember = (): Map<number, number> => {
    const memory = new Map(chosen);
    if (folder !== null) memory.set(multi[step], folder);
    setChosen(memory);
    return memory;
  };

  const finish = (groups: number[], memory: Map<number, number>) => {
    onDone(groups.map((group) => games[group].options[memory.get(group) ?? 0]));
  };

  const accept = () => {
    if (page === 1) {
      if (folder === null) return;
      const memory = remember();
      if (step < multi.length - 1) {
        showStep(step + 1, multi, memory);
        return;
      }
      finish(picked, memory);
      return;
    }
    const groups = inOrder(selected);
    if (groups.length === 0) return;
    const several = groups.filter((group) => games[group].options.length > 1);
    const memory = new Map<number, number>();
    setChosen(memory);
    if (several.length > 0) {
      setPicked(groups);
      setMulti(several);
      showStep(0, several, memory);
      return;
    }
    finish(groups, memory);
  };

  const back = () => {
    const memory = remember();
    if (step > 0) showStep(step - 1, multi, memory);
    else setPage(0);
  };

  /** QListWidget ExtendedSelection: click, Ctrl+click, Shift+click. */
  const click = (row: number, event: React.MouseEvent) => {
    if (event.shiftKey) {
      const [from, to] = anchor <= row ? [anchor, row] : [row, anchor];
      setSelected(Array.from({ length: to - from + 1 }, (_, index) => from + index));
      return;
    }
    setAnchor(row);
    if (event.ctrlKey || event.metaKey) {
      setSelected((now) => (now.includes(row) ? now.filter((other) => other !== row) : [...now, row]));
    } else {
      setSelected([row]);
    }
  };

  const onKey = (event: React.KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      accept();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const delta = event.key === "ArrowDown" ? 1 : -1;
    if (page === 1) {
      const count = games[multi[step]].options.length;
      setFolder((now) => Math.min(count - 1, Math.max(0, (now ?? 0) + delta)));
      return;
    }
    const row = Math.min(games.length - 1, Math.max(0, anchor + delta));
    setAnchor(row);
    setSelected([row]);
  };

  // OK: "Next" while a folder choice is still to come, else "Add Game(s)".
  let okText: string;
  let okEnabled: boolean;
  if (page === 1) {
    okText = step < multi.length - 1 ? tr("Next") : addText(picked.length);
    okEnabled = folder !== null;
  } else {
    const several = selected.some((group) => games[group].options.length > 1);
    okText = several ? tr("Next") : addText(selected.length);
    okEnabled = selected.length > 0;
  }

  const group = page === 1 ? games[multi[step]] : null;
  const counter = multi.length > 1 ? tr(" ({0} of {1})", step + 1, multi.length) : "";

  return (
    <Dialog
      title={listPage?.title ?? tr("Select {0} Game", name)}
      onClose={() => onDone(null)}
      minWidth={listPage ? 520 : 460}
      className="emulator-dialog"
    >
      {page === 0 ? (
        <>
          {listPage && (
            <div className="emu-back-row">
              <BackButton onClick={listPage.back} />
              <span className="emu-page-name">{listPage.name}</span>
            </div>
          )}
          <div className="dialog-label pre">
            {listPage?.prompt ??
              tr("The following profiles/games have been found for {0}.\nSelect one or more games to add:", name)}
          </div>
          <div className="emu-select-row">
            <label className="check-item">
              <input
                ref={selectAll}
                type="checkbox"
                disabled={games.length === 0}
                checked={allSelected}
                onChange={() => setSelected(allSelected ? [] : games.map((_, index) => index))}
              />
              <span>{tr("Select all games")}</span>
            </label>
          </div>
          <div ref={list} className="list-box emu-list" tabIndex={0} role="listbox" aria-multiselectable="true" onKeyDown={onKey}>
            {games.map((game, row) => (
              <div
                key={game.options[0].id + game.options[0].savePath}
                role="option"
                aria-selected={selected.includes(row)}
                className={`list-item emu-item ${selected.includes(row) ? "selected" : ""} ${selected.length > 1 ? "multi" : ""}`}
                onClick={(event) => click(row, event)}
                onDoubleClick={accept}
              >
                <span className="item-text">
                  {rowName(game)}
                </span>
              </div>
            ))}
          </div>
        </>
      ) : (
        <>
          <div className="emu-back-row">
            <BackButton onClick={back} />
          </div>
          {/* 3.x rich text: our translation, the game name escaped. */}
          <div
            className="dialog-label"
            dangerouslySetInnerHTML={{
              __html: tr(
                "<b>{0} has saves in more than one folder. Which one do you want to use?</b>{1}<br>The one saved last is selected.",
                escapeHtml(group ? gameName(group) : ""),
                counter,
              ),
            }}
          />
          <div ref={list} className="list-box emu-list" tabIndex={0} role="listbox" onKeyDown={onKey}>
            {group &&
              folderChoiceTexts(group.options).map((text, row) => (
                <div
                  key={group.options[row].id + group.options[row].savePath}
                  role="option"
                  aria-selected={folder === row}
                  title={group.options[row].savePath}
                  className={`list-item emu-item emu-choice ${folder === row ? "selected" : ""}`}
                  onClick={() => setFolder(row)}
                  onDoubleClick={accept}
                >
                  <span className="item-text">{text}</span>
                </div>
              ))}
          </div>
        </>
      )}
      <RomFolderLine romFolder={romFolder} />
      <div className="dialog-buttons">
        <RomFolderButton romFolder={romFolder} />
        <button type="button" className="save-button" disabled={!okEnabled} onClick={accept}>
          {okText}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
