import { describe, expect, it } from "vitest";
import { notePlace } from "./NotePopupWidget";

const window = { width: 720, height: 600 };
const box = { width: 288, height: 150 };

describe("place of the note popup", () => {
  it("goes below the icon, 50 px to the left (3.x)", () => {
    expect(notePlace({ left: 390, top: 118, bottom: 144 }, box, window)).toEqual({ left: 340, top: 148 });
  });
  it("stays inside the window", () => {
    expect(notePlace({ left: 20, top: 118, bottom: 144 }, box, window).left).toBe(5);
    expect(notePlace({ left: 700, top: 118, bottom: 144 }, box, window).left).toBe(427);
  });
  it("goes above the icon near the bottom, so it never covers it", () => {
    expect(notePlace({ left: 390, top: 500, bottom: 526 }, box, window).top).toBe(346);
  });
});
