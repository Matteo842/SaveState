// ControllerPanel.tsx — the controller settings, in place of the profile
// list (gui_components/controller_panel.py in 3.x): the switch, whether a
// controller is connected, what each button does, the shortcuts.

import { useEffect, useRef, useState } from "react";
import type { Service } from "../api/service";
import { asErrorView, type ControllerSettings, type ControllerState } from "../api/types";
import { errorBox } from "../common/errors";
import { tr } from "../common/i18n";
import { padFocus } from "../controller/focus";
import { badgeColor, DEFAULT_MAPPINGS, PAD_ACTIONS, PAD_BUTTONS } from "../controller/model";
import type { MessageOptions } from "../dialogs/Dialog";
import { ControllerShortcutsPanel } from "./ControllerShortcutsPanel";

/** 3.x: "Backup All" exists from three profiles on. */
export const MIN_PROFILES_FOR_ALL = 3;

interface Props {
  service: Service;
  /** The names in the list, for the shortcuts. */
  profiles: string[];
  selected: string | null;
  ask: (options: MessageOptions) => Promise<string | null>;
  addLog: (line: string) => void;
  /** Saved, or null. */
  onDone: (saved: ControllerSettings | null) => void;
}

export function ButtonName({ name }: { name: string }) {
  return (
    <span className="pad-button-name" style={{ background: badgeColor(name) }}>
      {name}
    </span>
  );
}

export function ControllerPanel({ service, profiles, selected, ask, addLog, onDone }: Props) {
  const [state, setState] = useState<ControllerState | null>(null);
  const [settings, setSettings] = useState<ControllerSettings | null>(null);
  const [connected, setConnected] = useState<number | null>(null);
  const [tab, setTab] = useState<"mapping" | "shortcuts">("mapping");
  const [saving, setSaving] = useState(false);
  const callbacks = useRef({ onDone, addLog });
  useEffect(() => {
    callbacks.current = { onDone, addLog };
  });

  useEffect(() => {
    let live = true;
    let stop: (() => void) | undefined;
    void service
      .onController((event) => event.type === "connected" && setConnected(event.count))
      .then((unlisten) => (live ? (stop = unlisten) : unlisten()));
    service
      .controllerState()
      .then((now) => {
        if (!live) return;
        setState(now);
        setSettings(now.settings);
        setConnected(now.connected);
      })
      .catch((error) => {
        callbacks.current.addLog(`controller: ${asErrorView(error).message}`);
        if (live) callbacks.current.onDone(null);
      });
    return () => {
      live = false;
      stop?.();
    };
  }, [service]);

  if (!state || !settings) return <fieldset className="group panel-group" />;
  const change = (patch: Partial<ControllerSettings>) => setSettings({ ...settings, ...patch });

  const save = async () => {
    setSaving(true);
    try {
      // A new row without buttons or without an action is not a shortcut.
      const shortcuts = settings.shortcuts.filter((shortcut) => shortcut.buttons.length > 0 || shortcut.action !== "");
      await service.saveControllerSettings({ ...settings, shortcuts });
      onDone({ ...settings, shortcuts });
    } catch (error) {
      addLog(`controller: ${asErrorView(error).message}`);
      setSaving(false);
      await ask({ title: tr("Controller Settings"), text: errorBox(asErrorView(error)), rich: true, icon: "critical" });
    }
  };

  // The support is off in the file: nobody looks for a controller.
  const status = !state.settings.enabled ? null : connected ? (
    <span className="pad-status on">{tr("● Controller connected")}</span>
  ) : (
    <span className="pad-status off">{tr("● No controller detected")}</span>
  );
  const buttons = PAD_BUTTONS.filter((name) => name !== "LT+RT" || profiles.length >= MIN_PROFILES_FOR_ALL);

  return (
    <fieldset className="group panel-group controller-group">
      <legend>{tr("Controller Settings")}</legend>
      <div className="panel-body controller-body">
        <div className="pad-top">
          <label className="pad-switch">
            <input type="checkbox" role="switch" checked={settings.enabled} onChange={(event) => change({ enabled: event.target.checked })} />
            {tr("Enable controller compatibility")}
          </label>
          <span className="panel-stretch" />
          {status}
        </div>
        <div className="pad-tabs" role="tablist">
          {(["mapping", "shortcuts"] as const).map((name) => (
            <button
              key={name}
              type="button"
              role="tab"
              aria-selected={tab === name}
              className={`pad-tab ${tab === name ? "current" : ""}`}
              onClick={() => setTab(name)}
            >
              {name === "mapping" ? tr("Button Mapping") : tr("Shortcuts")}
            </button>
          ))}
        </div>
        {tab === "mapping" ? (
          <fieldset className="group sub-group pad-mapping">
            <legend>{tr("Button Mapping")}</legend>
            <div className="pad-mapping-body">
              <div className="pad-hint">{tr("  D-pad / Left stick  →  Navigate profile list  (always)").trim()}</div>
              <div className="pad-grid">
                {buttons.map((name) => (
                  <ActionRow
                    key={name}
                    name={name}
                    action={settings.mappings[name] ?? ""}
                    onChange={(action) => change({ mappings: { ...settings.mappings, [name]: action } })}
                  />
                ))}
              </div>
              <div className="pad-hint pad-hold">
                <span className="pad-button-name" style={{ background: badgeColor("LT") }}>
                  {tr("Hold LT")}
                </span>
                {tr("Toggle General / Actions  (always)")}
              </div>
            </div>
          </fieldset>
        ) : (
          <ControllerShortcutsPanel
            shortcuts={settings.shortcuts}
            onChange={(shortcuts) => change({ shortcuts })}
            profiles={profiles}
            selected={selected}
            connected={Boolean(connected)}
            staysInTray={state.staysInTray}
          />
        )}
        <div className="panel-buttons">
          <button
            type="button"
            className="panel-button pad-reset"
            title={tr("Reset all button mappings to their default values")}
            onClick={() => change({ mappings: { ...settings.mappings, ...DEFAULT_MAPPINGS } })}
          >
            {tr("Reset defaults")}
          </button>
          <span className="panel-stretch" />
          <button type="button" className="panel-button save-button" disabled={saving} onClick={() => void save()}>
            {tr("Save")}
          </button>
          <button type="button" className="panel-button" data-pad-key="B" onClick={() => onDone(null)}>
            {tr("Cancel")}
          </button>
        </div>
      </div>
    </fieldset>
  );
}

function ActionRow({ name, action, onChange }: { name: string; action: string; onChange: (action: string) => void }) {
  const known = PAD_ACTIONS.some((one) => one.value === action);
  return (
    <>
      <ButtonName name={name} />
      <select className="combo" aria-label={name} value={action} onChange={(event) => onChange(event.target.value)}>
        {PAD_ACTIONS.map((one) => (
          <option key={one.value} value={one.value}>
            {one.label()}
          </option>
        ))}
        {/* Written by another version: shown as it is, and kept. */}
        {!known && <option value={action}>{action}</option>}
      </select>
    </>
  );
}

/** Follows the controller from the start of the page to its end. */
export function followController(service: Service) {
  padFocus.start();
  void service.onController((event) => padFocus.hear(event));
  service
    .controllerState()
    .then((state) => padFocus.setMappings(state.settings.mappings))
    // The page shows the reason in another way (StartError).
    .catch(() => {});
}
