// main.tsx — start of the page. Reads the settings, loads the language,
// draws the Home (or the questions before it, Startup.tsx), then tells Rust the first frame is on screen: the window
// stays hidden until then (no white flash, phase 0 lesson).

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./common/themes.css";
import "./MainWindow.css";
import "./dialogs/Dialog.css";
import "./dialogs/GameDialogs.css";
import "./Panels.css";
import "./cloud_utils/Cloud.css";
import "./Setup.css";
import "./controller/Controller.css";
import { getService, type Service } from "./api/service";
import { asErrorView, type ErrorView } from "./api/types";
import { errorHtml } from "./common/errors";
import { initLanguage } from "./common/i18n";
import { setLogWriter } from "./common/log";
import { followController } from "./gui_components/ControllerPanel";
import { Startup, themeOf } from "./Startup";

/** Shown when the app cannot start (no sandbox, broken config, ...). */
function StartError({ error }: { error: ErrorView }) {
  return (
    <div className="start-error">
      <h1>SaveState</h1>
      {/* Our own words, with <b>; no value inside. */}
      <p dangerouslySetInnerHTML={{ __html: errorHtml(error) }} />
      {error.details.map((line) => (
        <p key={line}>{line}</p>
      ))}
    </div>
  );
}

function afterFirstPaint(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
}

/** The errors of the page go to the log too. */
function logPageErrors(service: Service) {
  const report = (what: unknown) => {
    const text = what instanceof Error ? (what.stack ?? what.message) : asErrorView(what).message;
    service.logMessage("error", `page: ${text}`).catch(() => {});
  };
  window.addEventListener("error", (event) => report(event.error ?? event.message));
  window.addEventListener("unhandledrejection", (event) => report(event.reason));
}

async function start() {
  const root = createRoot(document.getElementById("root") as HTMLElement);
  const service = await getService();
  logPageErrors(service);
  setLogWriter((level, text) => void service.logMessage(level, text).catch(() => {}));
  const phase = (what: string) => void service.startPhase(what).catch(() => {});
  phase("the page runs");
  let settingsRead = false;
  try {
    const info = await service.appInfo();
    await initLanguage(info.language);
    settingsRead = true;
    document.documentElement.dataset.theme = themeOf(info);
    phase("settings and language ready in the page");
    const first = await service.startup(false);
    phase(first.question ? "the start has a question for the user" : "nothing to ask at the start");
    followController(service);
    root.render(
      <StrictMode>
        <Startup service={service} info={info} first={first} />
      </StrictMode>,
    );
  } catch (error) {
    // The setting of the language was not read: the one of the system.
    if (!settingsRead) await initLanguage("auto").catch(() => {});
    root.render(<StartError error={asErrorView(error)} />);
  }
  await afterFirstPaint();
  const millis = await service.windowReady().catch(() => -1);
  console.info(`window ready after ${millis} ms`);
}

void start();
