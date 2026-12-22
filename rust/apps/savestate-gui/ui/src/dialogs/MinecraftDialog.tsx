// MinecraftDialog.tsx — "Select Minecraft World" (3.x
// dialogs/minecraft_dialog.py): the worlds of the official launcher and of
// each Prism Launcher instance. The world gives the name and the folder of
// the new profile. It opens over "New Profile": Cancel goes back there.

import { useEffect, useRef, useState } from "react";
import type { MinecraftSourceView, MinecraftWorldView } from "../api/types";
import { tr } from "../common/i18n";
import { Dialog } from "./Dialog";

export function MinecraftDialog({
  sources,
  onDone,
}: {
  /** At least one. */
  sources: MinecraftSourceView[];
  onDone: (world: MinecraftWorldView | null) => void;
}) {
  // The first source with a world in it.
  const [source, setSource] = useState(() => Math.max(0, sources.findIndex((one) => one.worlds.length > 0)));
  const [row, setRow] = useState<number | null>(null);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => list.current?.focus(), []);
  const { worlds } = sources[source];
  const accept = () => {
    if (row !== null) onDone(worlds[row]);
  };
  const onKey = (event: React.KeyboardEvent) => {
    if (event.key === "Enter") accept();
    else if (event.key === "ArrowDown") setRow((now) => (worlds.length ? Math.min(worlds.length - 1, (now ?? -1) + 1) : null));
    else if (event.key === "ArrowUp") setRow((now) => (worlds.length ? Math.max(0, (now ?? 1) - 1) : null));
    else return;
    event.preventDefault();
  };
  return (
    <Dialog title={tr("Select Minecraft World")} onClose={() => onDone(null)} width={480} height={400} className="combo-dialog">
      {sources.length > 1 && (
        <label className="combo-row">
          <span className="dialog-label">{tr("Source:")}</span>
          <select
            className="combo"
            value={source}
            onChange={(event) => {
              setSource(Number(event.target.value));
              setRow(null);
            }}
          >
            {sources.map((one, index) => (
              <option key={one.saves} value={index}>
                {one.label}
              </option>
            ))}
          </select>
        </label>
      )}
      <div className="dialog-label">{tr("Select the world to create a profile for:")}</div>
      <div ref={list} className="list-box emu-list" role="listbox" tabIndex={0} onKeyDown={onKey}>
        {worlds.length === 0 && <div className="list-empty">{tr("No worlds found in this source")}</div>}
        {worlds.map((world, index) => (
          <div
            key={world.path}
            role="option"
            aria-selected={index === row}
            title={world.path}
            className={`list-item emu-item ${index === row ? "selected" : ""}`}
            onClick={() => setRow(index)}
            onDoubleClick={() => onDone(world)}
          >
            <span className="item-text">{world.worldName || world.folderName}</span>
          </div>
        ))}
      </div>
      <div className="dialog-buttons">
        <button type="button" className="save-button" disabled={row === null} onClick={accept}>
          {tr("OK")}
        </button>
        <button type="button" onClick={() => onDone(null)}>
          {tr("Cancel")}
        </button>
      </div>
    </Dialog>
  );
}
