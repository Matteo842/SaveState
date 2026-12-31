// SaveListRows.tsx — the "Find Games" section of the settings: the list of
// the save folders of many games. Downloading it is not a setting: it is done
// at once, without "Save".

import { useEffect, useState } from "react";
import type { Service } from "../api/service";
import type { ErrorView, SaveListView } from "../api/types";
import { asErrorView } from "../api/types";
import { errorLine } from "../common/errors";
import { formatDay } from "../common/format";
import { tr } from "../common/i18n";
import { SettingRow } from "./SettingsPages";

const LUDUSAVI_PAGE = "https://github.com/mtkennerly/ludusavi-manifest";

export function SaveListRows({ service }: { service: Service }) {
  /** undefined: not known yet. */
  const [list, setList] = useState<SaveListView | null | undefined>(undefined);
  const [problem, setProblem] = useState<ErrorView | null>(null);
  const [downloading, setDownloading] = useState(false);
  useEffect(() => {
    let open = true;
    service.saveList().then(
      (now) => open && setList(now),
      () => open && setList(null),
    );
    return () => {
      open = false;
    };
  }, [service]);

  const run = async (work: () => Promise<void>) => {
    setProblem(null);
    try {
      await work();
    } catch (error) {
      setProblem(asErrorView(error));
    }
  };
  const update = async () => {
    setDownloading(true);
    await run(async () => setList(await service.updateSaveList()));
    setDownloading(false);
  };

  let hint = "";
  if (problem) hint = errorLine(problem);
  else if (list) hint = tr("{0} games, updated on {1}.", new Intl.NumberFormat().format(list.games), formatDay(list.updated));
  else if (list === null) hint = tr("Not downloaded yet. With it, Find Games also recognizes the games that are not in any launcher.");
  let button = list ? tr("Update") : tr("Download");
  if (downloading) button = tr("Downloading...");
  return (
    <>
      <SettingRow title={tr("List of the save folders")} hint={hint} tone={problem ? "problem" : undefined}>
        <button type="button" className="panel-button" disabled={downloading || list === undefined} onClick={() => void update()}>
          {button}
        </button>
      </SettingRow>
      <SettingRow title="Ludusavi" hint={tr("The list comes from this free project, made with the data of PCGamingWiki.")}>
        <button type="button" className="panel-button" onClick={() => void run(() => service.openWebPage(LUDUSAVI_PAGE))}>
          {tr("Web page")}
        </button>
      </SettingRow>
    </>
  );
}
