// RommNewGame.tsx — the "+" of "Link to RomM": a new game in the RomM library
// for a profile whose game is not there. SaveState puts a small file in the
// folder of a console; the game appears when RomM scans that folder. SaveState
// starts the scan when it can, otherwise the user does, and the window waits
// for the game either way.

import { useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type RommGameRow, type RommNewGameView, type RommPlatformRow } from "../api/types";
import { escapeHtml } from "../common/format";
import { tr } from "../common/i18n";
import { Rich } from "../dialogs/Dialog";
import { rommCreateError } from "./cloudMessages";
import { consoleToSuggest, keyOf } from "./rommLinks";

/** Between two looks at the library. */
const LOOK_MS = 3000;
/** RomM was busy with another scan: asked again after this. */
const AGAIN_MS = 10_000;
/** A scan that takes longer may have failed: the user looks at it in RomM. */
const LATE_MS = 90_000;

interface Props {
  service: Service;
  /** The name of the profile. */
  name: string;
  /** Its saves are of a console game. */
  emulator: boolean;
  onBack: () => void;
  onCancel: () => void;
  /** There are other profiles after this one. */
  onSkip?: () => void;
  /** The game is in the library. */
  onFound: (game: RommGameRow) => void;
}

export function RommNewGame({ service, name: profile, emulator, onBack, onCancel, onSkip, onFound }: Props) {
  const [name, setName] = useState(profile);
  const [consoles, setConsoles] = useState<RommPlatformRow[] | null>(null);
  const [selected, setSelected] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [made, setMade] = useState<RommNewGameView | null>(null);
  const [late, setLate] = useState(false);

  useEffect(() => {
    let live = true;
    service.rommPlatforms().then(
      (rows) => {
        if (!live) return;
        setConsoles(rows);
        setSelected(consoleToSuggest(rows, emulator));
      },
      (error) => live && setProblem(rommCreateError(asErrorView(error), false)),
    );
    return () => {
      live = false;
    };
  }, [service, emulator]);

  const chosen = consoles?.find((row) => keyOf(row) === selected);
  const ready = chosen !== undefined && name.trim() !== "" && !creating;

  const create = async () => {
    if (!ready) return;
    setCreating(true);
    setProblem(null);
    try {
      setMade(await service.rommCreateGame(name, chosen.id));
    } catch (error) {
      setProblem(rommCreateError(asErrorView(error), chosen.id === null));
      setCreating(false);
    }
  };

  // New at each drawing: they do not start the wait again.
  const latest = useRef({ onFound, name });
  useEffect(() => {
    latest.current = { onFound, name };
  });
  useEffect(() => {
    if (!made) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const started = Date.now();
    const look = async () => {
      try {
        const game = await service.rommNewGame(made.platform, made.file);
        if (!live) return;
        if (game) return latest.current.onFound(game);
        setProblem(null);
        if (made.scan === "busy" && Date.now() - started >= AGAIN_MS) {
          const again = await service.rommCreateGame(latest.current.name, made.platform);
          if (live) setMade(again);
          return;
        }
      } catch (error) {
        // It may answer the next time.
        if (live) setProblem(rommCreateError(asErrorView(error), false));
      }
      if (!live) return;
      setLate(made.scan === "started" && Date.now() - started >= LATE_MS);
      timer = setTimeout(() => void look(), LOOK_MS);
    };
    void look();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [service, made]);

  const failure = problem && (
    <div className="romm-status failed" role="alert">
      <Rich text={problem} />
    </div>
  );
  const skip = onSkip && (
    <button type="button" disabled={creating && !made} onClick={onSkip}>
      {tr("Skip")}
    </button>
  );
  if (made) {
    const file = escapeHtml(made.file);
    const where = escapeHtml(chosen?.name ?? "");
    let text = tr("RomM is adding <b>{0}</b> to the library...", file);
    if (made.scan === "busy") text = tr("RomM is busy with another scan: SaveState will ask again by itself.");
    if (made.scan === "byHand" || late) text = tr("<b>Start a scan of {0} in RomM.</b> The profile is linked as soon as {1} appears in the library.", where, file);
    return (
      <>
        <div className="romm-new" role="status">
          <Rich text={text} />
          <div className="romm-status">{tr("If you close this window the file stays in RomM: the profile can be linked later.")}</div>
          {failure}
        </div>
        <div className="dialog-buttons">
          {skip}
          <button type="button" onClick={onCancel}>
            {tr("Close")}
          </button>
        </div>
      </>
    );
  }
  return (
    <>
      <div className="romm-new">
        <Rich text={tr("RomM keeps the backups inside a game. For a game that is not there, SaveState puts <b>a small placeholder file</b> in the RomM library. The game itself is not uploaded.")} />
        <label className="link-field">
          <span className="dialog-label">{tr("Name:")}</span>
          <input
            className="text-input"
            autoFocus
            value={name}
            onFocus={(event) => event.target.select()}
            onChange={(event) => setName(event.target.value)}
            onKeyDown={(event) => event.key === "Enter" && void create()}
          />
        </label>
        <label className="link-field">
          <span className="dialog-label">{tr("Console in RomM:")}</span>
          <select className="combo" value={selected} disabled={!consoles} onChange={(event) => setSelected(event.target.value)}>
            {!chosen && <option value="">{consoles || problem ? tr("Choose...") : tr("Loading...")}</option>}
            {consoles?.map((row) => (
              <option key={keyOf(row)} value={keyOf(row)}>
                {row.id === null ? tr("{0} (new in RomM)", row.name) : row.name}
              </option>
            ))}
          </select>
        </label>
        {failure}
      </div>
      <div className="dialog-buttons">
        <button type="button" className="romm-unlink" disabled={creating} onClick={onBack}>
          {tr("Back")}
        </button>
        <button type="button" className="save-button" disabled={!ready} onClick={() => void create()}>
          {tr("Create and link")}
        </button>
        {skip}
        <button type="button" onClick={onCancel}>
          {tr("Cancel")}
        </button>
      </div>
    </>
  );
}
