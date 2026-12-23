// Startup.tsx — what comes before the Home (3.x main.py): the questions of
// `ss_service::startup`, one at a time, until nothing is left to ask. Then
// the Home is made, automatic backup and the check for updates start. With
// nothing to ask, as almost always, main.tsx already read what the Home
// shows: it is the first thing drawn.

import { useCallback, useEffect, useRef, useState } from "react";
import type { Service } from "./api/service";
import { type AppInfo, asErrorView, type ConfigProblem, type ProfileRow, type StartupView, type Theme } from "./api/types";
import { type FirstList, readFirstList } from "./common/firstDrawing";
import { initLanguage } from "./common/i18n";
import { useMessageBox } from "./dialogs/Dialog";
import { FirstLaunchDialog } from "./dialogs/FirstLaunchDialog";
import { StartupDialog } from "./dialogs/StartupDialog";
import { CloseGlyph, MinimizeGlyph } from "./gui_components/svg_icons";
import { MainWindow } from "./MainWindow";

/** A drive that comes back, and SaveState 3 that is closed, are noticed
 *  within this time. */
const LOOK_AGAIN_MS = 3000;

interface Props {
  service: Service;
  info: AppInfo;
  first: StartupView;
  /** Nothing to ask: the Home is the first thing drawn, with these rows. */
  list: FirstList | null;
}

interface Home {
  info: AppInfo;
  notes: ConfigProblem[];
  list: FirstList;
}

export function themeOf(info: AppInfo): Theme {
  return info.theme === "light" ? "light" : "dark";
}

/** No answer: an empty list, and the reason in the log. */
export function firstList(service: Service, asked?: Promise<ProfileRow[]>): Promise<FirstList> {
  return readFirstList(service, asked).catch((error) => {
    void service.logMessage("error", `list: ${asErrorView(error).message}`);
    return { rows: [], counted: null };
  });
}

export function Startup({ service, info, first, list }: Props) {
  const [view, setView] = useState(first);
  const [home, setHome] = useState<Home | null>(list && { info, notes: first.notes, list });
  /** Changes with the language: every text is written again. */
  const [, setLanguage] = useState("");
  const [messageBox, ask] = useMessageBox();
  const problemsSeen = useRef(false);
  const opening = useRef(list !== null);

  const open = useCallback(
    async (now: StartupView) => {
      if (opening.current) return;
      opening.current = true;
      if (now.restartNeeded) {
        try {
          await service.restart();
          return;
        } catch (error) {
          // This window already uses the new place: it can go on.
          void service.logMessage("warning", `restart: ${asErrorView(error).message}`);
        }
      }
      // The answers may have changed the language and the theme.
      const fresh = await service.appInfo().catch(() => info);
      await initLanguage(fresh.language);
      document.documentElement.dataset.theme = themeOf(fresh);
      setHome({ info: fresh, notes: now.notes, list: await firstList(service) });
      service.startupDone().catch((error) => service.logMessage("error", `start: ${asErrorView(error).message}`));
    },
    [service, info],
  );

  const look = useCallback(async () => {
    try {
      setView(await service.startup(problemsSeen.current));
    } catch (error) {
      void service.logMessage("error", `start: ${asErrorView(error).message}`);
    }
  }, [service]);

  const { question } = view;
  useEffect(() => {
    if (!question) void Promise.resolve().then(() => open(view));
  }, [question, view, open]);

  // What can change while the question is open: the drive, SaveState 3.
  const kind = question?.kind === "from3x" && !question.running ? undefined : question?.kind;
  useEffect(() => {
    if (kind !== "settingsMissing" && kind !== "backupFolderMissing" && kind !== "from3x") return;
    const timer = setInterval(() => {
      if (kind === "settingsMissing") service.answerStartup({ kind: "retry" }).then(look, () => {});
      else void look();
    }, LOOK_AGAIN_MS);
    return () => clearInterval(timer);
  }, [kind, look, service]);

  if (home) {
    return <MainWindow service={service} info={home.info} firstTheme={themeOf(home.info)} firstList={home.list} notes={home.notes} />;
  }
  const drag = { onMouseDown: (event: React.MouseEvent) => event.button === 0 && void service.startDragging() };
  return (
    <div className="main-window">
      <div className="title-bar startup-bar">
        <span className="title-label" {...drag}>
          SaveState - 4.0
        </span>
        <span className="title-spacer" {...drag} />
        <button type="button" className="title-button" onClick={() => void service.minimize()}>
          <MinimizeGlyph />
        </button>
        <button type="button" className="title-button close-button" onClick={() => void service.quit()}>
          <CloseGlyph />
        </button>
      </div>
      <div className="content" />
      {question?.kind === "firstLaunch" && (
        <FirstLaunchDialog
          service={service}
          ask={ask}
          onLanguage={async (choice) => setLanguage(await initLanguage(choice))}
          onDone={() => void look()}
        />
      )}
      {question && question.kind !== "firstLaunch" && (
        <StartupDialog
          service={service}
          question={question}
          ask={ask}
          onAnswered={() => void look()}
          onProblemsSeen={() => {
            problemsSeen.current = true;
            void look();
          }}
        />
      )}
      {messageBox}
    </div>
  );
}
