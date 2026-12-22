import { describe, expect, it } from "vitest";
import type { UpdateState, UpdateView } from "../api/types";
import { indicatorMark, percent, progressText, updateDetail, updateProblem } from "./updates";

const release: UpdateView = {
  current: "4.0.0",
  latest: "v4.1",
  newer: true,
  skipped: false,
  releaseName: null,
  releaseUrl: null,
  notes: null,
  publishedAt: null,
  install: { canInstall: true, program: null, problemCode: null, problem: null, managerCommand: null },
};

describe("updates", () => {
  it("shows a mark only when there is something to do", () => {
    const mark = (state: UpdateState) => indicatorMark(state);
    expect(mark({ state: "available", release })).toBe("available");
    expect(mark({ state: "available", release: { ...release, skipped: true } })).toBeNull();
    expect(mark({ state: "downloading", done: 0, total: 0, release })).toBe("downloading");
    expect(mark({ state: "downloaded", release })).toBe("downloaded");
    expect(mark({ state: "failed", error: { code: "updateNetwork", message: "", details: [] }, release: null })).toBe("error");
    for (const state of ["idle", "checking", "upToDate", "installing"] as const) {
      expect(mark({ state, release: null })).toBeNull();
    }
  });

  it("writes the progress as 3.x", () => {
    expect(progressText(8_840_000, 20_971_520)).toBe("42%  (8.4 MB / 20.0 MB)");
    expect(progressText(2048, 0)).toBe("2.0 KB");
    expect(percent(5, 4)).toBe(100);
  });

  it("explains an error in words and keeps the detail", () => {
    expect(updateProblem("updateDidNotStart")).toContain("put back");
    expect(updateProblem("somethingNew")).toBe("Unknown error");
    expect(updateDetail({ code: "updateNetwork", message: "timed out", details: [] })).toBe("timed out");
    expect(updateDetail({ code: "busy", message: "busy", details: [] })).toBe("");
  });
});
