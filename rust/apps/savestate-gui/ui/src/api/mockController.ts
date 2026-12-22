// mockController.ts — a pretended controller for the page in a browser.
// Drive it from the console: `pad.press("A")`, `pad.press("Down", 3)`,
// `pad.hold("LT")`, `pad.release()`, `pad.plug()`, `pad.unplug()`,
// `pad.shortcut(0)` and `pad.shortcut(0, true)` (from the tray).
//   ?pad=on|off|none   connected (with two shortcuts), support off, no
//                      controller (the usual)

import type { ControllerDirection, ControllerEvent, ControllerSettings } from "./types";
import type { Service } from "./service";
import { DEFAULT_MAPPINGS } from "../controller/model";

const DIRECTIONS: Record<string, ControllerDirection> = { Up: "up", Down: "down", Left: "left", Right: "right" };

export function mockController(state: string | null, staysInTray: () => boolean): ControllerMethods {
  const listeners = new Set<(event: ControllerEvent) => void>();
  const tell = (event: ControllerEvent) => listeners.forEach((listener) => listener(event));
  let count = state === "on" ? 1 : 0;
  let settings: ControllerSettings = {
    enabled: state !== "off",
    mappings: { ...DEFAULT_MAPPINGS },
    shortcuts:
      state === "on"
        ? [
            { buttons: ["A", "LB"], action: "backup", targetProfile: "Hollow Lantern", inBackground: true, extra: {} },
            { buttons: ["View/Select", "LT", "RT"], action: "delete", targetProfile: "", inBackground: false, extra: {} },
          ]
        : [],
  };
  const down = new Set<string>();
  const hold = (name: string) => {
    down.add(DIRECTIONS[name] ? `D-${name}` : name);
    tell({ type: "down", buttons: [...down] });
    if (DIRECTIONS[name]) tell({ type: "move", to: DIRECTIONS[name], repeat: false });
    else if (down.has("LT") && down.has("RT")) {
      tell({ type: "ltHeld", on: false });
      tell({ type: "bothTriggers" });
    } else if (name === "LT") tell({ type: "ltHeld", on: true });
    else if (name !== "RT") tell({ type: "press", button: name });
  };
  const release = () => {
    const held = down.has("LT");
    down.clear();
    tell({ type: "down", buttons: [] });
    if (held) tell({ type: "ltHeld", on: false });
  };
  const plug = (now: number) => {
    count = now;
    tell({ type: "connected", count });
  };
  Object.assign(window, {
    pad: {
      hold,
      release,
      press: (name: string, times = 1) => {
        for (let at = 0; at < times; at += 1) {
          hold(name);
          release();
        }
      },
      plug: () => plug(1),
      unplug: () => plug(0),
      shortcut: (index: number, background = false) =>
        tell({ type: "shortcut", shortcut: settings.shortcuts[index], background }),
    },
  });
  return {
    controllerState: async () => ({
      settings: structuredClone(settings),
      connected: settings.enabled ? count : null,
      staysInTray: staysInTray(),
    }),
    saveControllerSettings: async (next) => {
      settings = structuredClone(next);
    },
    showWindow: async () => {},
    onController: async (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

type ControllerMethods = Pick<Service, "controllerState" | "saveControllerSettings" | "showWindow" | "onController">;
