import { describe, expect, it } from "vitest";
import type { CloudSyncView } from "../api/types";
import { cloudError, connectionLost, deleteMessage, downloadMessage, linkError, rommCreateError, uploadMessage } from "./cloudMessages";

const view = (patch: Partial<CloudSyncView>): CloudSyncView => ({
  uploaded: [],
  downloaded: [],
  deleted: [],
  failed: [],
  skipped: [],
  unchanged: 0,
  cancelled: false,
  ...patch,
});
const failure = (folder: string) => ({ folder, file: "b.zip", code: "cloudServer", message: "507 full" });

describe("uploadMessage", () => {
  it("tells complete, partial and nothing to do apart", () => {
    expect(uploadMessage("webdav", view({ uploaded: ["A/1.zip", "B/1.zip"] }), 2)).toMatchObject({ ok: true, title: "Upload Complete" });
    const partial = uploadMessage("webdav", view({ uploaded: ["A/1.zip"], unchanged: 3 }), 2);
    expect(partial.title).toBe("Upload Complete (Partial)");
    expect(partial.text).toContain("1 of 2 profile(s). 1 up-to-date");
    expect(uploadMessage("webdav", view({ unchanged: 3 }), 2).title).toBe("No Upload Needed");
  });
  it("never says complete when something failed or did not fit", () => {
    const failed = uploadMessage("webdav", view({ uploaded: ["A/1.zip"], failed: [failure("A")] }), 1);
    expect(failed.ok).toBe(false);
    expect(failed.title).toBe("Upload Complete (Partial)");
    expect(failed.text).toContain("b.zip: WebDAV answered with an error");
    const full = uploadMessage("webdav", view({ skipped: [["A/1.zip", "storageLimit"]] }), 1);
    expect(full.ok).toBe(false);
    expect(full.text).toContain("storage limit");
  });
  it("counts what went up before a cancel", () => {
    expect(uploadMessage("webdav", view({ uploaded: ["A/1.zip"], cancelled: true }), 3).text).toContain("1");
  });
});

describe("downloadMessage", () => {
  it("adds what was linked and what still needs a profile", () => {
    const done = downloadMessage("webdav", view({ downloaded: ["A/1.zip", "B/1.zip"], unchanged: 1 }), 1, 1);
    expect(done.title).toBe("Download Complete");
    expect(done.text).toContain("Downloaded 2 file(s). Skipped 1 file(s)");
    expect(done.text).toContain("1 profile(s) linked");
    expect(done.text).toContain("1 backup folder(s) still need a profile");
  });
  it("a failed download is not 'nothing needed'", () => {
    const failed = downloadMessage("webdav", view({ failed: [failure("A")] }), 0, 0);
    expect(failed.ok).toBe(false);
    expect(failed.title).toBe("Download Complete");
    expect(failed.text).toContain("1 file(s) not downloaded");
  });
});

describe("errors", () => {
  const error = (code: string, details: string[] = []) => ({ code, message: "english", details });
  it("has a sentence for the usual problems, and never the English text", () => {
    expect(cloudError("ftp", error("cloudAuth"))).toBe("<b>Username or password is wrong.</b>");
    expect(cloudError("webdav", error("cloudConnect"))).toContain("WebDAV does not answer");
    expect(cloudError("ftp", error("somethingNew"))).not.toContain("english");
    expect(linkError(error("linkFolderInUse", ["Alpha"]))).toContain("'Alpha'");
  });
  it("tells which permissions a new game in RomM needs", () => {
    expect(rommCreateError(error("cloudForbidden"), false)).toContain("platforms.read, roms.write.");
    expect(rommCreateError(error("cloudForbidden"), true)).toContain("platforms.write");
    expect(rommCreateError(error("cloudAuth"), true)).toBe(cloudError("romm", error("cloudAuth")));
  });
  it("knows which problems end the connection", () => {
    expect(connectionLost("cloudAuth")).toBe(true);
    expect(connectionLost("busy")).toBe(false);
    expect(connectionLost("cloudServer")).toBe(false);
  });
  it("says how many folders were deleted, also with failures", () => {
    const done = deleteMessage("webdav", { deleted: ["A"], failed: [failure("B")], cancelled: false }, 2);
    expect(done).toMatchObject({ ok: false });
    expect(done.text).toContain("1 of 2");
  });
});
