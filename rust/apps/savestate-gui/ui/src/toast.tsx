// toast.tsx — the notification card (NotificationPopup in gui/gui_utils.py):
// app name, title with a success or error mark, message. A click anywhere
// closes it; otherwise it closes itself after 12 seconds.

import { createRoot } from "react-dom/client";
import appIcon from "../../icons/icon.png";
import type { ToastContent } from "./api/types";
import { Icon } from "./gui_components/svg_icons";
import "./toast.css";

const DURATION_MS = 12_000;

declare global {
  interface Window {
    saveStateToast?: ToastContent;
  }
}

async function close() {
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().close();
  } catch {
    window.close();
  }
}

function Toast({ content }: { content: ToastContent }) {
  const ok = content.kind === "success";
  return (
    <div className="toast-card" data-theme={content.theme} onMouseDown={() => void close()}>
      <div className="toast-header">
        <img src={appIcon} width={20} height={20} alt="" />
        <span className="toast-app">SaveState</span>
        <span className="toast-close">✕</span>
      </div>
      <div className="toast-title-row">
        <Icon name={ok ? "notifySuccess" : "notifyError"} size={20} />
        <span className="toast-title">{content.title}</span>
      </div>
      <div className="toast-message">{content.message}</div>
    </div>
  );
}

const content: ToastContent = window.saveStateToast ?? {
  kind: "success",
  title: "Backup Complete",
  message: "Preview",
  theme: "dark",
};
document.documentElement.dataset.theme = content.theme;
createRoot(document.getElementById("toast") as HTMLElement).render(<Toast content={content} />);
setTimeout(() => void close(), DURATION_MS);
