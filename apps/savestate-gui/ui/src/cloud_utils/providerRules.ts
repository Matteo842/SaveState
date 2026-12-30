// providerRules.ts — what the provider windows know about their values:
// what is missing, whether the saved password still belongs to them, which
// options matter now. No drawing here.

import type { FtpSetup, GitSetup, ProviderSetup, RommSetup, SmbSetup, WebDavSetup } from "../api/types";
import { tr } from "../common/i18n";

/** A needed field that is empty, and what to say there. */
export interface MissingField {
  field: string;
  text: string;
}

/** The saved password belongs to the saved server and user: with others the
 *  service asks for it again, so the window does not promise it. */
export function keepsPassword(setup: ProviderSetup, saved: ProviderSetup): boolean {
  if (setup.kind === "git" || saved.kind !== setup.kind || !setup.passwordSaved) return false;
  if (setup.kind === "romm") return setup.url.trim() === (saved as RommSetup).url;
  if (setup.username.trim() !== (saved as SmbSetup).username) return false;
  if (setup.kind === "smb") return setup.path.trim() === (saved as SmbSetup).path;
  if (setup.kind === "webdav") return setup.url.trim() === (saved as WebDavSetup).url;
  return setup.host.trim() === (saved as FtpSetup).host && setup.port === (saved as FtpSetup).port;
}

/** The needed fields that are empty, from the top. */
export function missingFields(setup: ProviderSetup, saved: ProviderSetup): MissingField[] {
  const missing: MissingField[] = [];
  const need = (field: string, there: boolean, text: string) => {
    if (!there) missing.push({ field, text });
  };
  if (setup.kind === "smb") need("path", setup.path.trim() !== "", tr("Please enter a network path."));
  if (setup.kind === "ftp") need("host", setup.host.trim() !== "", tr("Please enter a server address."));
  if (setup.kind === "webdav") need("url", setup.url.trim() !== "", tr("Please enter a WebDAV URL."));
  if (setup.kind === "git") need("repoPath", setup.repoPath.trim() !== "", tr("Please enter a repository path."));
  if (setup.kind === "romm") {
    need("url", setup.url.trim() !== "", tr("Please enter the address of RomM."));
    need("password", Boolean(setup.password) || keepsPassword(setup, saved), tr("Please enter a token."));
  }
  if (setup.kind === "webdav" || (setup.kind === "smb" && setup.useCredentials)) {
    need("username", setup.username.trim() !== "", tr("Please enter a username."));
    need("password", Boolean(setup.password) || keepsPassword(setup, saved), tr("Please enter a password."));
  }
  return missing;
}

export type ServerType = "" | "nextcloud" | "owncloud";

/** The kind of server an address belongs to. */
export function serverTypeOf(url: string): ServerType {
  if (/\/remote\.php\/dav\/files\//.test(url)) return "nextcloud";
  return /\/remote\.php\/webdav\/?$/.test(url) ? "owncloud" : "";
}

/** An address that says itself that nothing is encrypted: no certificate. */
export function isPlainHttp(url: string): boolean {
  return /^\s*http:\/\//i.test(url);
}

/** Something under "Advanced Options" is not as usual: they start open. */
export function hasUnusualOptions(setup: ProviderSetup): boolean {
  switch (setup.kind) {
    case "ftp":
      return !setup.passiveMode;
    case "webdav":
      return setup.useDigest;
    case "git":
      return !["", "main"].includes(setup.branch.trim()) || (hasRemote(setup) && !(setup.autoPush && setup.autoPull));
    default:
      return false;
  }
}

/** Push and pull need somewhere to go. */
export function hasRemote(setup: GitSetup): boolean {
  return setup.remoteUrl.trim() !== "";
}
