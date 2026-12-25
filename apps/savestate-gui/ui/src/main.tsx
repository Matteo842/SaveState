// main.tsx — start of the page. Reads the settings, loads the language,
// and the list, draws the Home (or the questions before it, Startup.tsx),
// waits for the pictures in view, then tells Rust that the page is drawn: the
// window stays hidden until then, so it appears complete. What is slow comes
// after: automatic backup, updates, cloud.

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./common/themes.css";
import "./common/lines.css";
import "./MainWindow.css";
import "./dialogs/Dialog.css";
import "./dialogs/GameDialogs.css";
import "./Panels.css";
import "./Themes.css";
import "./cloud_utils/Cloud.css";
import "./Setup.css";
import "./controller/Controller.css";
import { getService, type Service } from "./api/service";
import { asErrorView, type ErrorView } from "./api/types";
import { errorHtml } from "./common/errors";
import { picturesInView } from "./common/firstDrawing";
import { initLanguage } from "./common/i18n";
import { setLogWriter } from "./common/log";
import { choiceOf, setUserThemes, showTheme, themeOf } from "./common/theme";
import { followController } from "./gui_components/ControllerPanel";
import { firstList, Startup } from "./Startup";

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
  /** Something to answer or to read: the window is shown in any case. */
  let asks = true;
  let home = false;
  try {
    const [info, themeFiles] = await Promise.all([
      service.appInfo(),
      // Without them SaveState starts all the same, Dark or Light.
      service.userThemes().catch((error) => {
        service.logMessage("error", `themes: ${asErrorView(error).message}`).catch(() => {});
        return [];
      }),
    ]);
    setUserThemes(themeFiles);
    showTheme(themeOf(choiceOf(info)));
    // Together: none needs the others. The rows are used only when there is
    // nothing to ask.
    const rows = service.listProfiles();
    rows.catch(() => {});
    const [first] = await Promise.all([service.startup(false), initLanguage(info.language)]);
    settingsRead = true;
    asks = first.question !== null;
    phase(asks ? "the start has a question for the user" : "settings read, nothing to ask at the start");
    const list = asks || first.restartNeeded ? null : await firstList(service, rows);
    home = list !== null;
    if (list) phase(list.counted ? "the list is ready, its backups are still being counted" : "the list is ready");
    followController(service);
    root.render(
      <StrictMode>
        <Startup service={service} info={info} first={first} list={list} />
      </StrictMode>,
    );
  } catch (error) {
    // The setting of the language was not read: the one of the system.
    if (!settingsRead) await initLanguage("auto").catch(() => {});
    asks = true;
    root.render(<StartError error={asErrorView(error)} />);
  }
  await afterFirstPaint();
  const pictures = await picturesInView();
  await afterFirstPaint();
  phase(`the page is drawn, ${pictures.ready} of ${pictures.all} pictures ready`);
  const millis = await service.windowReady(asks).catch(() => -1);
  console.info(`window ready after ${millis} ms`);
  // After a question Startup.tsx says it, once the Home is there.
  if (home) service.startupDone().catch((error) => service.logMessage("error", `start: ${asErrorView(error).message}`));
}

void start();
