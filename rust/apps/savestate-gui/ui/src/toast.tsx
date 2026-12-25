// toast.tsx — the page of one notification window (src/toast.rs). It asks
// Rust what to show, writes the words in the language of the user, says how
// tall it is (Rust then shows the window at its place) and closes itself.
// On Wayland it only gives the finished text back: the desktop shows it.
//
// The browser preview (`pnpm dev`) does not use this page: mock.ts draws
// the same card inside the main one.

import { useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import type { ThemeFile, ToastContent, ToastGame } from "./api/types";
import { initLanguage } from "./common/i18n";
import { oneLine } from "./common/log";
import { cloudText, noticeText } from "./common/notices";
import { choiceOf, setUserThemes, showTheme, themeOf, THEMES } from "./common/theme";
import { NotificationPopup } from "./gui_components/NotificationPopup";
import "./common/themes.css";
import "./common/lines.css";
import "./toast.css";

async function start() {
  const { convertFileSrc, invoke } = await import("@tauri-apps/api/core");
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const window = getCurrentWindow();
  const root = document.getElementById("toast") as HTMLElement;

  // Listen first: the upload may start while the page loads.
  let changed: (content: ToastContent) => void = () => {};
  await window.listen<ToastContent>("toast-changed", (event) => changed(event.payload));
  const first = await invoke<ToastContent | null>("toast_content");
  if (!first) {
    await window.close();
    return;
  }
  await initLanguage(first.language);
  const choice = choiceOf(first);
  if (!THEMES.some(({ id }) => id === choice[choice.side])) {
    setUserThemes(await invoke<ThemeFile[]>("user_themes").catch(() => []));
  }
  showTheme(themeOf(choice));

  const { title, message } = noticeText(first);
  void invoke("log_message", { level: "info", text: `Notification: "${title}": ${oneLine(message)}` });
  if (first.native) {
    const body = first.cloud ? `${message}\n${cloudText(first.cloud)}` : message;
    await invoke("toast_native", { title, body, durationMs: first.durationMs });
    return;
  }

  const iconUrl = (game: ToastGame, size: number) =>
    `${convertFileSrc(game.id, "icon")}?size=${Math.ceil(size * devicePixelRatio)}&v=${game.icon}`;

  function Page({ start: initial }: { start: ToastContent }) {
    const [content, setContent] = useState(initial);
    useLayoutEffect(() => {
      changed = setContent;
    }, []);
    // Measured at once: a hidden window draws no frame to wait for.
    useLayoutEffect(() => {
      void invoke("toast_ready", { height: root.getBoundingClientRect().height });
    }, [content]);
    return <NotificationPopup content={content} iconUrl={iconUrl} onClose={() => void window.close()} />;
  }
  createRoot(root).render(<Page start={first} />);
}

void start();
