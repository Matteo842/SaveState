import { describe, expect, it } from "vitest";
import { oneLine } from "./log";

describe("oneLine", () => {
  it("drops the tags and the line breaks of a message", () => {
    expect(oneLine("Delete <b>Hades</b>?<br><br/>Its backups\n\nstay.")).toBe("Delete Hades? Its backups stay.");
  });

  it("keeps a path and a comparison as they are", () => {
    expect(oneLine("C:\\Saves\\A < B")).toBe("C:\\Saves\\A < B");
  });
});
