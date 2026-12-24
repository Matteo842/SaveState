// mockToasts.tsx — the notifications of the browser preview: the same cards
// as the real windows (toast.tsx), stacked inside the page as src/toast.rs
// stacks them on the screen (three at most, then a queue).

import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { NotificationPopup } from "../gui_components/NotificationPopup";
import type { ToastContent, ToastGame } from "./types";

const MAX_OPEN = 3;

export interface MockToast {
  id: number;
  content: ToastContent;
}

export interface MockToasts {
  show: (content: Omit<ToastContent, "theme" | "themeDark" | "themeLight" | "language" | "native">) => number;
  setCloud: (id: number, cloud: ToastContent["cloud"]) => void;
}

export function mockToasts(iconUrl: (game: ToastGame, size: number) => string): MockToasts {
  let toasts: MockToast[] = [];
  let next = 0;
  let draw: (toasts: MockToast[]) => void = () => {};
  const set = (changed: MockToast[]) => {
    toasts = changed;
    draw(toasts);
  };

  function Stack() {
    const [shown, setShown] = useState(toasts);
    useEffect(() => {
      draw = setShown;
      setShown(toasts);
    }, []);
    return shown.slice(0, MAX_OPEN).map(({ id, content }) => (
      <div key={id} style={{ padding: 14 }}>
        <NotificationPopup
          content={content}
          iconUrl={iconUrl}
          onClose={() => set(toasts.filter((toast) => toast.id !== id))}
        />
      </div>
    ));
  }

  const place = document.createElement("div");
  // The first one at the bottom; the page under it still gets the clicks.
  place.style.cssText = "position:fixed;right:10px;bottom:10px;z-index:1000;display:flex;flex-direction:column-reverse";
  document.body.append(place);
  createRoot(place).render(<Stack />);

  return {
    show: (content) => {
      next += 1;
      set([...toasts, { id: next, content: { ...content, theme: "", themeDark: "", themeLight: "", language: "", native: false } }]);
      return next;
    },
    setCloud: (id, cloud) =>
      set(toasts.map((toast) => (toast.id === id ? { id, content: { ...toast.content, cloud } } : toast))),
  };
}
