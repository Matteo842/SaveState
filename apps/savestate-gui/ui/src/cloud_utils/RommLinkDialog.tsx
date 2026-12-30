// RommLinkDialog.tsx — "Link to RomM": which game of the RomM library gets
// the backups of a profile. The library is searched on the server, first
// with the name of the profile; two versions of a game are told apart by the
// console and the file. The "+" creates a game that is not there
// (RommNewGame.tsx).

import { useEffect, useId, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type RommGameRow, type RommGamesView } from "../api/types";
import { escapeHtml, plainText } from "../common/format";
import { tr } from "../common/i18n";
import { Dialog, type MessageOptions, Rich, yesNo } from "../dialogs/Dialog";
import { LineIcon } from "../gui_components/lineIcons";
import { cloudError } from "./cloudMessages";
import { RommNewGame } from "./RommNewGame";
import { gameToSuggest } from "./rommLinks";

/** Typing goes on for this long before the server is asked. */
const PAUSE_MS = 350;

/** "skip" = this one not, the next one yes. */
export type RommLinkAnswer = "linked" | "skip" | "cancel";

interface Props {
  service: Service;
  folder: string;
  /** The name of the profile. */
  name: string;
  /** Its saves are of a console game. */
  emulator: boolean;
  /** It has a link already: it can change or go. */
  linked: boolean;
  /** Several profiles, one window after the other: which one this is. */
  step?: { at: number; of: number };
  ask: (options: MessageOptions) => Promise<string | null>;
  onDone: (answer: RommLinkAnswer) => void;
}

/** What the search answered; `text` is what was asked. */
type Found = { text: string; view: RommGamesView } | { text: string; problem: string };

export function RommLinkDialog({ service, folder, name, emulator, linked, step, ask, onDone }: Props) {
  const [text, setText] = useState(name);
  const [found, setFound] = useState<Found | null>(null);
  /** undefined = being read; null = not in the library any more. */
  const [current, setCurrent] = useState<RommGameRow | null | undefined>(undefined);
  const [selected, setSelected] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);
  /** The "+" was pressed. */
  const [adding, setAdding] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const id = useId();

  useEffect(() => {
    if (!linked) return;
    let live = true;
    service.rommLinkedGame(folder).then(
      (game) => live && setCurrent(game),
      // The search below says what is wrong.
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [service, folder, linked]);

  const first = useRef(true);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(
      () => {
        first.current = false;
        service.rommGames(text).then(
          (view) => {
            if (!live) return;
            setFound({ text, view });
            setSelected(gameToSuggest(view, folder, text));
            if (list.current) list.current.scrollTop = 0;
          },
          (error) => live && setFound({ text, problem: plainText(cloudError("romm", asErrorView(error))) }),
        );
      },
      first.current ? 0 : PAUSE_MS,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [service, folder, text]);

  const searching = found?.text !== text;
  const games = found && "view" in found ? found.view.games : [];
  const chosen = games.find((game) => game.id === selected);
  const ready = chosen !== undefined && !searching && !saving && chosen.linkedTo !== folder;

  const save = async (game: number | null) => {
    setSaving(true);
    try {
      await service.rommLink(folder, game);
      onDone("linked");
    } catch (error) {
      setSaving(false);
      await ask({ title: tr("Link to RomM"), text: cloudError("romm", asErrorView(error)), rich: true, icon: "warning" });
    }
  };
  const link = async (game: RommGameRow) => {
    if (searching || saving || game.linkedTo === folder) return;
    await take(game);
  };
  const take = async (game: RommGameRow) => {
    if (game.linkedTo !== null && game.linkedTo !== folder) {
      const answer = await ask({
        title: tr("Link to RomM"),
        text: tr(
          "<b>This game is already linked to '{0}'.</b> A game takes the backups of one profile only.\n\n<b>Link it to '{1}' instead?</b>",
          escapeHtml(game.linkedTo),
          escapeHtml(name),
        ),
        rich: true,
        icon: "question",
        buttons: yesNo(false),
      });
      if (answer !== "yes") return;
    }
    await save(game.id);
  };

  const onKey = (event: React.KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      if (chosen && ready) void link(chosen);
    } else if ((event.key === "ArrowDown" || event.key === "ArrowUp") && games.length > 0) {
      event.preventDefault();
      const at = games.findIndex((game) => game.id === selected);
      const next = at < 0 ? 0 : Math.min(games.length - 1, Math.max(0, at + (event.key === "ArrowDown" ? 1 : -1)));
      setSelected(games[next].id);
      document.getElementById(`${id}-${games[next].id}`)?.scrollIntoView({ block: "nearest" });
    }
  };

  let status = tr("Searching...");
  if (!searching && found) {
    if ("problem" in found) status = found.problem;
    else if (games.length === 0) status = tr("No games found. Press + to create the game in RomM.");
    else if (found.view.total > games.length) status = tr("The first {0} games of {1}: type more of the name.", games.length, found.view.total);
    else status = tr("Games found: {0}", games.length);
  }
  const failed = !searching && found !== null && "problem" in found;
  const more = step !== undefined && step.at < step.of;

  const frame = {
    title: step && step.of > 1 ? `${tr("Link to RomM")} (${step.at}/${step.of})` : tr("Link to RomM"),
    onClose: () => onDone("cancel"),
    width: 600,
    className: "cloud-dialog romm-link-dialog",
  };
  if (adding) {
    return (
      <Dialog {...frame}>
        <RommNewGame
          {...{ service, name, emulator }}
          onBack={() => setAdding(false)}
          onCancel={() => onDone("cancel")}
          onSkip={more ? () => onDone("skip") : undefined}
          onFound={(game) => {
            // If it is not linked in the end, it is in the list.
            setAdding(false);
            setFound({ text, view: { games: [game], total: 1 } });
            setSelected(game.id);
            void take(game);
          }}
        />
      </Dialog>
    );
  }

  return (
    <Dialog {...frame} height={520}>
      <div className="dialog-label">
        <Rich text={tr("In which game of RomM do the backups of <b>{0}</b> go?", escapeHtml(name))} />
      </div>
      <div className="romm-search">
        <input
          className="text-input"
          autoFocus
          value={text}
          placeholder={tr("Search...")}
          aria-label={tr("Search...")}
          onFocus={(event) => event.target.select()}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={onKey}
        />
        <button
          type="button"
          className="romm-add"
          title={tr("Create the game in RomM")}
          aria-label={tr("Create the game in RomM")}
          disabled={saving}
          onClick={() => setAdding(true)}
        >
          <LineIcon name="add" />
        </button>
      </div>
      <div
        ref={list}
        className={`romm-games ${searching ? "searching" : ""}`}
        role="listbox"
        tabIndex={0}
        aria-label={tr("Link to RomM")}
        aria-activedescendant={chosen ? `${id}-${chosen.id}` : undefined}
        onKeyDown={onKey}
      >
        {games.map((game) => (
          <div
            key={game.id}
            id={`${id}-${game.id}`}
            role="option"
            aria-selected={game.id === selected}
            className={`romm-game ${game.id === selected ? "selected" : ""}`}
            onClick={() => setSelected(game.id)}
            onDoubleClick={() => void link(game)}
          >
            <span className="romm-game-name" title={game.name}>
              {game.name}
            </span>
            <span className="romm-game-platform" title={game.platform}>
              {game.platform}
            </span>
            <span className="romm-game-file" title={game.file}>
              {game.file}
            </span>
            {game.linkedTo !== null && (
              <span className="romm-game-linked" title={game.linkedTo}>
                {game.linkedTo === folder ? tr("Linked now") : tr("Linked to {0}", game.linkedTo)}
              </span>
            )}
          </div>
        ))}
      </div>
      <div className={`romm-status ${failed ? "failed" : ""}`} role="status">
        {status}
      </div>
      {linked && current !== undefined && (
        <div className="romm-status">
          {current
            ? tr("Now: {0} ({1}). The backups already sent stay on that game.", current.name, current.platform)
            : tr("The game linked before is not in RomM any more.")}
        </div>
      )}
      <div className="dialog-buttons">
        {linked && (
          <button type="button" className="romm-unlink" disabled={saving} onClick={() => void save(null)}>
            {tr("Remove link")}
          </button>
        )}
        <button type="button" className="save-button" disabled={!ready} onClick={() => chosen && void link(chosen)}>
          {tr("Link")}
        </button>
        {more && (
          <button type="button" disabled={saving} onClick={() => onDone("skip")}>
            {tr("Skip")}
          </button>
        )}
        <button type="button" onClick={() => onDone("cancel")}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
