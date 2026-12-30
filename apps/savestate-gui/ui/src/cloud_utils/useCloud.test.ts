// @vitest-environment happy-dom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Service } from "../api/service";
import type { CloudSetupView } from "../api/types";
import { type Cloud, useCloud } from "./useCloud";

const GB = 1024 ** 3;

describe("Upload to Cloud from the Home, not connected yet", () => {
  let root: Root;
  let cloud: Cloud;
  const ask = vi.fn(async () => "no");
  const cloudSync = vi.fn();
  const setup = { activeProvider: "smb", configured: ["smb"], sync: { maxCloudStorageEnabled: true, maxCloudStorageGb: 1 } } as unknown as CloudSetupView;
  const service = {
    onEvent: async () => () => {},
    onGoogleSignIn: async () => () => {},
    onAutoBackup: async () => () => {},
    cloudSetup: async () => setup,
    cloudLocal: async () => ({ folders: [], profiles: [], compared: null }),
    cloudFolders: async () => [{ folder: "Comet", size: 2 * GB }],
    cloudSync,
  } as unknown as Service;
  const nothing = () => {};

  function Page() {
    cloud = useCloud({ service, ask, addLog: nothing, setStatus: nothing, reloadProfiles: nothing, showDialog: async () => null as never });
    return null;
  }

  beforeEach(async () => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    root = createRoot(document.body.appendChild(document.createElement("div")));
    await act(async () => root.render(createElement(Page)));
  });
  afterEach(async () => act(async () => root.unmount()));

  it("is offered as soon as a service is set up", async () => {
    expect(cloud.usable).toBe(false);
    await act(async () => void (await cloud.loadSetup()));
    expect(cloud.connection).toBe("off");
    expect(cloud.usable).toBe(true);
  });

  it("knows the size of the cloud right after connecting: the limit still stops it", async () => {
    await act(async () => void (await cloud.loadSetup()));
    // The same `cloud` for both, as in one click of the menu.
    const clicked = cloud;
    await act(async () => {
      expect(await clicked.connect()).toBeNull();
      await clicked.transferNow("upload", ["Comet"]);
    });
    expect(ask).toHaveBeenCalledOnce();
    expect(cloudSync).not.toHaveBeenCalled();
    expect(cloud.connection).toBe("on");
  });
});

describe("Upload to RomM of profiles without a game", () => {
  it("asks for each game once, and sends only what has one", async () => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    const links: Record<string, number> = { Alpha: 1 };
    const sent = vi.fn(async () => ({ uploaded: [], downloaded: [], deleted: [], failed: [], skipped: [], unchanged: 1, cancelled: false }));
    const service = {
      onEvent: async () => () => {},
      onGoogleSignIn: async () => () => {},
      onAutoBackup: async () => () => {},
      cloudSetup: async () => ({ activeProvider: "romm", configured: ["romm"], rommLinks: { ...links }, sync: { showSyncNotifications: false } }),
      cloudLocal: async () => ({ folders: [], profiles: [], compared: null }),
      cloudFolders: async () => [],
      cloudSync: sent,
    } as unknown as Service;
    const asked: string[] = [];
    /** What the user answers to each window. */
    let answers: string[] = [];
    const showDialog = async <T,>(make: (done: (value: T) => void) => unknown): Promise<T> => {
      const { props } = make(() => {}) as { props: { folder: string } };
      asked.push(props.folder);
      const answer = answers.shift();
      if (answer === "linked") links[props.folder] = 5;
      return answer as T;
    };
    const nothing = () => {};
    let cloud = null as unknown as Cloud;
    function Page() {
      cloud = useCloud({ service, ask: async () => null, addLog: nothing, setStatus: nothing, reloadProfiles: nothing, showDialog });
      return null;
    }
    const root = createRoot(document.body.appendChild(document.createElement("div")));
    await act(async () => root.render(createElement(Page)));
    await act(async () => void (await cloud.loadSetup()));
    const upload = (...folders: string[]) => act(async () => cloud.transferNow("upload", folders));

    answers = ["linked", "skip", "cancel"];
    await upload("Alpha", "Beta", "Gamma", "Delta", "Epsilon");
    expect(asked).toEqual(["Beta", "Gamma", "Delta"]);
    expect(sent).toHaveBeenLastCalledWith("upload", ["Alpha", "Beta"]);

    // The ones left out are not asked again.
    await upload("Alpha", "Gamma", "Epsilon");
    expect(asked).toHaveLength(3);
    expect(sent).toHaveBeenLastCalledWith("upload", ["Alpha"]);
    // Alone, the service says why nothing goes up.
    await upload("Gamma");
    expect(sent).toHaveBeenLastCalledWith("upload", ["Gamma"]);
    // Nothing chosen: nothing is sent.
    answers = ["cancel"];
    await upload("Zeta");
    expect(sent).toHaveBeenCalledTimes(3);
    await act(async () => root.unmount());
  });
});
