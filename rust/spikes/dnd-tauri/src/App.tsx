import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { readDataTransfer, sendFilesToWebView2 } from "./dropData";

// The drop cases of phase 0 (docs/rust-rewrite/03-piano-migrazione.md §2).
const CASES = [
  { id: "lnk-game", label: ".lnk di un gioco" },
  { id: "lnk-folder", label: ".lnk a una cartella" },
  { id: "url-steam", label: ".url di Steam" },
  { id: "url-epic", label: ".url di Epic" },
  { id: "steam-library", label: "Gioco trascinato dalla libreria Steam" },
  { id: "folder-exe", label: "Cartella con eseguibili" },
  { id: "twenty-files", label: "20 file insieme" },
  { id: "other", label: "Altro" },
];

type Channel = "tauri-native" | "html5" | "webview2";

interface DropRecord {
  id: string;
  time: string;
  window: string;
  caseId: string;
  channel: Channel;
  data: unknown;
}

const windowLabel = getCurrentWindow().label;
const isNative = windowLabel === "native";
let nextDrop = 1;

function newDropId(): string {
  return `${windowLabel}-${Date.now()}-${nextDrop++}`;
}

export function App() {
  const [records, setRecords] = useState<DropRecord[]>([]);
  const [hover, setHover] = useState<string | null>(null);
  const [caseId, setCaseId] = useState("lnk-game");
  const [startupMs, setStartupMs] = useState<number | null>(null);
  const [logPath, setLogPath] = useState("");
  const caseRef = useRef(caseId);
  caseRef.current = caseId;

  function add(channel: Channel, data: unknown, id = newDropId()) {
    const record: DropRecord = {
      id,
      time: new Date().toLocaleTimeString("it-IT"),
      window: windowLabel,
      caseId: caseRef.current,
      channel,
      data,
    };
    setRecords((old) => [record, ...old]);
    invoke("record_drop", { entry: record }).catch((err) => console.error(err));
  }

  // Show the hidden window once the first frame is ready.
  useEffect(() => {
    let done = false;
    const ready = () => {
      if (done) return;
      done = true;
      invoke<{ startup_ms: number | null }>("window_ready").then((r) => setStartupMs(r.startup_ms));
    };
    requestAnimationFrame(() => requestAnimationFrame(ready));
    // A hidden webview may not run animation frames: fall back to a timer.
    const timer = setTimeout(ready, 50);
    invoke<string>("get_case").then(setCaseId);
    invoke<string>("get_log_path").then(setLogPath);
    return () => clearTimeout(timer);
  }, []);

  // Case selection is shared by both windows.
  useEffect(() => {
    const unlisten = listen<string>("case-changed", (e) => setCaseId(e.payload));
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // Channel 1: Tauri native drop handler (only active in window A).
  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent((event) => {
      const p = event.payload;
      if (p.type === "enter") setHover(`nativo: ${p.paths.length} percorsi`);
      else if (p.type === "leave") setHover(null);
      else if (p.type === "drop") {
        setHover(null);
        add("tauri-native", { paths: p.paths, position: p.position });
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // Channel 2: HTML5 drop (window B; window A logs it too if it ever arrives).
  useEffect(() => {
    const onDragOver = (e: DragEvent) => {
      e.preventDefault(); // without this the webview opens the dropped file
      if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    };
    const onDragEnter = (e: DragEvent) => {
      e.preventDefault();
      setHover(`HTML5: ${Array.from(e.dataTransfer?.types ?? []).join(", ")}`);
    };
    const onDragLeave = (e: DragEvent) => {
      if (e.relatedTarget === null) setHover(null);
    };
    const onDrop = (e: DragEvent) => {
      e.preventDefault();
      setHover(null);
      if (!e.dataTransfer) return;
      const { info, files } = readDataTransfer(e.dataTransfer);
      const id = newDropId();
      const sent = sendFilesToWebView2(id, files);
      add("html5", { ...info, sentToWebView2: sent }, id);
    };
    document.addEventListener("dragover", onDragOver);
    document.addEventListener("dragenter", onDragEnter);
    document.addEventListener("dragleave", onDragLeave);
    document.addEventListener("drop", onDrop);
    return () => {
      document.removeEventListener("dragover", onDragOver);
      document.removeEventListener("dragenter", onDragEnter);
      document.removeEventListener("dragleave", onDragLeave);
      document.removeEventListener("drop", onDrop);
    };
  }, []);

  // Channel 3: real file paths read by Rust from WebView2 (Windows, window B).
  useEffect(() => {
    const unlisten = listen<{ drop_id: string; paths: string[]; error: string | null }>(
      "webview2-paths",
      (e) => {
        // The event reaches both windows: keep only the drops made on this one.
        if (e.payload.drop_id.startsWith(`${windowLabel}-`)) {
          add("webview2", e.payload, e.payload.drop_id);
        }
      },
    );
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  function changeCase(id: string) {
    setCaseId(id);
    invoke("set_case", { caseId: id });
  }

  return (
    <div className={`app ${hover ? "hovering" : ""}`}>
      <header>
        <div className="title">
          <span className={`badge ${isNative ? "a" : "b"}`}>{isNative ? "A" : "B"}</span>
          <div>
            <h1>{isNative ? "Drop nativo Tauri" : "Drop HTML5 + WebView2"}</h1>
            <p>
              {isNative
                ? "Gestore nativo attivo: arrivano solo percorsi di file."
                : "Gestore nativo spento: testo/URL via HTML5, percorsi via WebView2."}
            </p>
          </div>
        </div>
        <div className="meta">
          Pronta in <strong>{startupMs ?? "…"} ms</strong>
          <span className="dim"> dalla creazione del processo</span>
        </div>
      </header>

      <section className="controls">
        <label>
          Caso in prova
          <select value={caseId} onChange={(e) => changeCase(e.target.value)}>
            {CASES.map((c) => (
              <option key={c.id} value={c.id}>
                {c.label}
              </option>
            ))}
          </select>
        </label>
        <button onClick={() => invoke("show_test_toast")}>Notifica di prova</button>
        <button className="ghost" onClick={() => setRecords([])}>
          Pulisci
        </button>
      </section>

      <div className="dropzone">{hover ? `In arrivo… ${hover}` : "Trascina qui"}</div>

      <ul className="records">
        {records.map((r) => (
          <li key={`${r.id}-${r.channel}`} className={`record ${r.channel}`}>
            <div className="record-head">
              <span className="channel">{r.channel}</span>
              <span>{CASES.find((c) => c.id === r.caseId)?.label ?? r.caseId}</span>
              <span className="dim">{r.time}</span>
            </div>
            <pre>{JSON.stringify(r.data, null, 2)}</pre>
          </li>
        ))}
      </ul>

      <footer className="dim">Risultati salvati in {logPath}</footer>
    </div>
  );
}
