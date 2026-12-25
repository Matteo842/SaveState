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
