// ControllerShortcutsPanel.tsx — the "Shortcuts" tab: up to three buttons
// together do one action, for one profile
// (gui_components/controller_shortcuts_panel.py in 3.x). The buttons are
// chosen all at once, by pressing them together; 3.x asked for one at a time.

import { useEffect, useRef, useState } from "react";
import type { ControllerShortcut } from "../api/types";
import { tr } from "../common/i18n";
import { padFocus } from "../controller/focus";
import {
  badgeColor,
  MAX_SHORTCUT_BUTTONS,
  MAX_SHORTCUTS,
  PAD_ACTIONS,
  PROFILE_ACTIONS,
  SHORTCUT_ACTIONS,
} from "../controller/model";
import { PlusGlyph, TrashIcon } from "./svg_icons";
import { type Capture, newCapture, nextCapture } from "../controller/capture";

/** Nobody pressed anything: the buttons work again. */
const CAPTURE_MS = 8000;

interface Props {
  shortcuts: ControllerShortcut[];
  onChange: (shortcuts: ControllerShortcut[]) => void;
  profiles: string[];
  /** The profile selected in the list: the first choice of a new one. */
  selected: string | null;
  connected: boolean;
  /** Closing the window leaves SaveState in the tray. */
  staysInTray: boolean;
}

export function ControllerShortcutsPanel({ shortcuts, onChange, profiles, selected, connected, staysInTray }: Props) {
  const list = useRef<HTMLDivElement>(null);
  const add = () => {
    onChange([...shortcuts, { buttons: [], action: "", targetProfile: selected ?? "", inBackground: false, extra: {} }]);
    // Its buttons are what the controller chooses next.
    setTimeout(() => padFocus.goTo(list.current?.lastElementChild?.querySelector<HTMLElement>(".pad-slots")), 0);
  };
  return (
    <div className="pad-shortcuts">
      <div className="pad-shortcuts-top">
        <span>{tr("Controller Shortcuts")}</span>
        <span className="panel-stretch" />
        <button
          type="button"
          className="pad-add"
          title={tr("Add new shortcut profile")}
          aria-label={tr("Add new shortcut profile")}
          disabled={shortcuts.length >= MAX_SHORTCUTS}
          onClick={add}
        >
          <PlusGlyph size={14} />
        </button>
      </div>
      <div ref={list} className="pad-shortcut-list">
        {shortcuts.length === 0 && <div className="pad-empty">{tr("No shortcut profiles yet. Press + to create one.")}</div>}
        {shortcuts.map((shortcut, index) => (
          <ShortcutRow
            // The rows have no name of their own and never change place.
            key={index}
            shortcut={shortcut}
            profiles={profiles}
            connected={connected}
            staysInTray={staysInTray}
            sameAs={sameButtons(shortcuts, index)}
            onChange={(patch) => onChange(shortcuts.map((one, at) => (at === index ? { ...one, ...patch } : one)))}
            onRemove={() => onChange(shortcuts.filter((_, at) => at !== index))}
          />
        ))}
      </div>
    </div>
  );
}

/** Which shortcut before `index` (from 1) has the same buttons, in any order.
 *  The first one that matches is the only one that runs (ss-controller). */
export function sameButtons(shortcuts: ControllerShortcut[], index: number): number | null {
  const key = (one: ControllerShortcut) => [...one.buttons].sort().join("+");
  if (shortcuts[index].buttons.length === 0) return null;
  const first = shortcuts.findIndex((one) => key(one) === key(shortcuts[index]));
  return first < index ? first + 1 : null;
}

interface RowProps {
  shortcut: ControllerShortcut;
  profiles: string[];
  connected: boolean;
  staysInTray: boolean;
  /** The number of the shortcut above with the same buttons: that one wins. */
  sameAs: number | null;
  onChange: (patch: Partial<ControllerShortcut>) => void;
  onRemove: () => void;
}

function ShortcutRow({ shortcut, profiles, connected, staysInTray, sameAs, onChange, onRemove }: RowProps) {
  const [capture, setCapture] = useState<Capture | null>(null);
  const capturing = capture !== null;

  // While it waits, the buttons only say their name: `padFocus` gives them
  // here and does nothing else with them.
  useEffect(() => {
    if (!capturing) return;
    const stop = () => setCapture(null);
    padFocus.setCapture((down) => setCapture((now) => now && nextCapture(now, down)));
    const timer = setTimeout(stop, CAPTURE_MS);
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && stop();
    window.addEventListener("mousedown", stop, true);
    window.addEventListener("keydown", onKey, true);
    return () => {
      padFocus.setCapture(null);
      clearTimeout(timer);
      window.removeEventListener("mousedown", stop, true);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [capturing]);

  // Every button is up again: these are the ones.
  const chosen = capture?.done ? capture.buttons : null;
  const [handled, setHandled] = useState<string[] | null>(null);
  if (chosen && chosen !== handled) {
    setHandled(chosen);
    setCapture(null);
    onChange({ buttons: chosen });
  }

  const buttons = capture ? capture.buttons : shortcut.buttons;
  const slots = Array.from({ length: MAX_SHORTCUT_BUTTONS }, (_, index) => buttons[index] ?? null);
  const labels = new Map(PAD_ACTIONS.map((one) => [one.value, one.label]));
  const actions = SHORTCUT_ACTIONS.includes(shortcut.action) ? SHORTCUT_ACTIONS : [...SHORTCUT_ACTIONS, shortcut.action];
  const targets = shortcut.targetProfile && !profiles.includes(shortcut.targetProfile) ? [shortcut.targetProfile, ...profiles] : profiles;
  const waiting = tr("Press …");

  return (
    <div className="pad-shortcut">
      <div className="pad-shortcut-row">
        <button
          type="button"
          className={`pad-slots ${capturing ? "capturing" : ""}`}
          disabled={!connected}
          title={connected ? undefined : tr("● No controller detected").replace("● ", "")}
          aria-label={buttons.length ? buttons.join(" + ") : tr("Assign")}
          onClick={() => setCapture(newCapture(padFocus.isDown()))}
        >
          {slots.map((name, index) => (
            <span key={index} className="pad-slot-place">
              {index > 0 && <span className="pad-plus">+</span>}
              <span className={`pad-slot ${name ? "assigned" : ""}`} style={name ? { background: badgeColor(name) } : undefined}>
                {name ?? (capturing ? waiting : tr("Assign"))}
              </span>
            </span>
          ))}
        </button>
        <span className="pad-arrow">→</span>
        <select
          className="combo pad-action"
          aria-label={tr("Shortcuts")}
          value={shortcut.action}
          onChange={(event) => onChange({ action: event.target.value })}
        >
          {actions.map((value) => (
            <option key={value} value={value}>
              {value === "" ? tr("(None — choose action)") : (labels.get(value)?.() ?? value)}
            </option>
          ))}
        </select>
        <button type="button" className="pad-remove" title={tr("Remove this shortcut")} aria-label={tr("Remove this shortcut")} onClick={onRemove}>
          <TrashIcon size={16} />
        </button>
      </div>
      <div className="pad-shortcut-row">
        {PROFILE_ACTIONS.has(shortcut.action) && (
          <select
            className="combo pad-target"
            aria-label={tr("Profile")}
            value={shortcut.targetProfile}
            onChange={(event) => onChange({ targetProfile: event.target.value })}
          >
            <option value="">{tr("(Selected profile)")}</option>
            {targets.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        )}
        <label className="check-row" title={staysInTray ? undefined : tr("Enable 'Minimize to tray on close' in Settings first")}>
          <input
            type="checkbox"
            checked={shortcut.inBackground}
            // One that is on can always be turned off.
            disabled={!staysInTray && !shortcut.inBackground}
            onChange={(event) => onChange({ inBackground: event.target.checked })}
          />
          {tr("Active when app is closed (system tray)")}
        </label>
      </div>
      {sameAs !== null && (
        <div className="pad-same" role="alert">
          {tr("Same buttons as shortcut {0}: only that one works.", sameAs)}
        </div>
      )}
    </div>
  );
}
