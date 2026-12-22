// main.tsx — start of the page. Reads the settings, loads the language,
// draws the Home, then tells Rust the first frame is on screen: the window
// stays hidden until then (no white flash, phase 0 lesson).

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./common/themes.css";
import "./MainWindow.css";
import "./dialogs/Dialog.css";
import "./dialogs/GameDialogs.css";
import "./Panels.css";
import "./cloud_utils/Cloud.css";
import { getService } from "./api/service";
import { asErrorView, type ErrorView, type Theme } from "./api/types";
import { initLanguage } from "./common/i18n";
import { MainWindow } from "./MainWindow";

/** Shown when the app cannot start (no sandbox, broken config, ...). */
function StartError({ error }: { error: ErrorView }) {
  return (
    <div className="start-error">
      <h1>SaveState</h1>
      <p>
        <b>{error.code}</b>: {error.message}
      </p>
      {error.details.map((line) => (
        <p key={line}>{line}</p>
      ))}
    </div>
  );
}

function afterFirstPaint(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
}

async function start() {
  const root = createRoot(document.getElementById("root") as HTMLElement);
  const service = await getService();
  try {
    const info = await service.appInfo();
    await initLanguage(info.language);
    const theme: Theme = info.theme === "light" ? "light" : "dark";
    document.documentElement.dataset.theme = theme;
    root.render(
      <StrictMode>
        <MainWindow service={service} info={info} firstTheme={theme} />
      </StrictMode>,
    );
  } catch (error) {
    root.render(<StartError error={asErrorView(error)} />);
  }
  await afterFirstPaint();
  const millis = await service.windowReady().catch(() => -1);
  console.info(`window ready after ${millis} ms`);
}

void start();
