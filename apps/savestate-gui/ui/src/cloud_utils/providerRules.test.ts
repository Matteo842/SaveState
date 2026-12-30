import { expect, test } from "vitest";
import type { ProviderSetup } from "../api/types";
import { hasUnusualOptions, isPlainHttp, keepsPassword, missingFields, serverTypeOf } from "./providerRules";

type Of<Kind> = Extract<ProviderSetup, { kind: Kind }>;
const smb: Of<"smb"> = { kind: "smb", path: "\\\\nas\\backup", useCredentials: true, username: "player", autoConnect: false, passwordSaved: true };
const ftp: Of<"ftp"> = {
  kind: "ftp",
  host: "nas.local",
  port: 21,
  username: "player",
  basePath: "/",
  useTls: false,
  verifySsl: true,
  passiveMode: true,
  autoConnect: false,
  passwordSaved: true,
};
const webdav: Of<"webdav"> = {
  kind: "webdav",
  url: "https://cloud.example.com/remote.php/webdav/",
  username: "player",
  verifySsl: true,
  useDigest: false,
  autoConnect: false,
  passwordSaved: true,
};
const git: Of<"git"> = { kind: "git", repoPath: "D:\\saves", remoteUrl: "", branch: "main", autoPush: true, autoPull: true, autoConnect: false };
const romm: Of<"romm"> = { kind: "romm", url: "https://romm.example.com", verifySsl: true, autoConnect: false, passwordSaved: true };
const fields = (setup: ProviderSetup, saved: ProviderSetup) => missingFields(setup, saved).map((one) => one.field);

test("the saved password is only for the saved server and user", () => {
  for (const saved of [smb, ftp, webdav]) {
    expect(keepsPassword(saved, saved)).toBe(true);
    expect(keepsPassword({ ...saved, username: " player " }, saved)).toBe(true);
    expect(keepsPassword({ ...saved, username: "other" }, saved)).toBe(false);
    expect(keepsPassword({ ...saved, passwordSaved: false }, saved)).toBe(false);
  }
  expect(keepsPassword({ ...smb, path: "\\\\other\\backup" }, smb)).toBe(false);
  expect(keepsPassword({ ...ftp, host: "other.local" }, ftp)).toBe(false);
  expect(keepsPassword({ ...ftp, port: 2121 }, ftp)).toBe(false);
  expect(keepsPassword({ ...webdav, url: "https://other.example.com/" }, webdav)).toBe(false);
  expect(keepsPassword(git, git)).toBe(false);
  expect(keepsPassword({ ...romm, url: ` ${romm.url} ` }, romm)).toBe(true);
  expect(keepsPassword({ ...romm, url: "https://other.example.com" }, romm)).toBe(false);
});

test("only what is needed can be missing", () => {
  expect(fields({ ...smb, path: " " }, smb)).toEqual(["path", "password"]);
  expect(fields({ ...smb, username: "", password: "" }, smb)).toEqual(["username", "password"]);
  expect(fields({ ...smb, username: "", useCredentials: false }, smb)).toEqual([]);
  expect(fields({ ...ftp, host: "", username: "", passwordSaved: false }, ftp)).toEqual(["host"]);
  expect(fields({ ...webdav, username: "other" }, webdav)).toEqual(["password"]);
  expect(fields({ ...webdav, username: "other", password: "new" }, webdav)).toEqual([]);
  expect(fields({ ...git, repoPath: "" }, git)).toEqual(["repoPath"]);
  expect(fields(git, git)).toEqual([]);
  expect(fields(romm, romm)).toEqual([]);
  expect(fields({ ...romm, url: "" }, romm)).toEqual(["url", "password"]);
  expect(fields({ ...romm, url: "https://other.example.com", password: "rmm_x" }, romm)).toEqual([]);
});

test("the address tells the kind of server and the encryption", () => {
  expect(serverTypeOf("https://cloud.example.com/remote.php/dav/files/player/")).toBe("nextcloud");
  expect(serverTypeOf(webdav.url)).toBe("owncloud");
  expect(serverTypeOf("https://dav.example.com/")).toBe("");
  expect(isPlainHttp(" HTTP://nas.local/dav")).toBe(true);
  expect(isPlainHttp("https://nas.local/dav")).toBe(false);
});

test("the advanced options start open only when one is unusual", () => {
  for (const usual of [smb, ftp, webdav, git, { ...git, branch: "" }, { ...git, autoPush: false }]) {
    expect(hasUnusualOptions(usual)).toBe(false);
  }
  expect(hasUnusualOptions({ ...ftp, passiveMode: false })).toBe(true);
  expect(hasUnusualOptions({ ...webdav, useDigest: true })).toBe(true);
  expect(hasUnusualOptions({ ...git, branch: "saves" })).toBe(true);
  expect(hasUnusualOptions({ ...git, remoteUrl: "https://git.example.com/a.git", autoPush: false })).toBe(true);
});
