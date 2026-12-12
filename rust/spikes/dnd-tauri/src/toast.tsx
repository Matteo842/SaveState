import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./toast.css";

const VISIBLE_MS = 4500;
const FADE_MS = 300;

function Toast() {
  const content = window.__TOAST__ ?? { title: "SaveState", body: "" };
  const [leaving, setLeaving] = useState(false);

  const close = () => {
    setLeaving(true);
    setTimeout(() => getCurrentWindow().close(), FADE_MS);
  };

  useEffect(() => {
    const timer = setTimeout(close, VISIBLE_MS);
    return () => clearTimeout(timer);
  }, []);

  return (
    <div className={`toast ${leaving ? "leaving" : ""}`} onClick={close}>
      <img src="/icon.png" alt="" />
      <div className="text">
        <strong>{content.title}</strong>
        <span>{content.body}</span>
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Toast />);
