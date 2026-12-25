import { describe, expect, it } from "vitest";
import { memberOrder } from "./GroupDialog";

describe("order of the profiles in the group dialog", () => {
  it("puts the checked ones first, each part by name", () => {
    const profiles = ["beta", "Alpha", "Zeta", "delta"].map((name) => ({ id: name, name }));
    expect(memberOrder(profiles, ["Zeta", "beta"]).map((profile) => profile.name)).toEqual(["beta", "Zeta", "Alpha", "delta"]);
  });
});
