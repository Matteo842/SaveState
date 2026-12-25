// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Service } from "../api/service";
import type { ProfileRow } from "../api/types";
import { LIST_WAIT_MS, PAINT_WAIT_MS, painted, picturesInView, PICTURES_WAIT_MS, readFirstList } from "./firstDrawing";

const row = (backupCount: number): ProfileRow => ({
  id: "1",
  name: "Moon Quest",
  isGroup: false,
  favorite: false,
  note: null,
  icon: null,
  backupCount,
  lastBackup: null,
  members: [],
  unsupported: null,
  listError: null,
});

/** The list comes after `millis`; without the backups at once. */
function serviceWith(millis: number) {
  const listProfiles = vi.fn(
    (withoutBackups?: boolean) =>
      new Promise<ProfileRow[]>((resolve) => {
        if (withoutBackups) resolve([row(0)]);
        else setTimeout(() => resolve([row(5)]), millis);
      }),
  );
  return { service: { listProfiles } as unknown as Service, listProfiles };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  document.body.replaceChildren();
});

describe("the first drawing", () => {
  afterEach(() => vi.unstubAllGlobals());

  // WebKit on Linux: the window stayed hidden for ever.
  it("does not wait for ever when a hidden window is not drawn", async () => {
    let done = 0;
    vi.stubGlobal("requestAnimationFrame", (draw: () => void) => setTimeout(draw, 10));
    void painted().then(() => (done = 1));
    await vi.advanceTimersByTimeAsync(20);
    expect(done).toBe(1);

    vi.stubGlobal("requestAnimationFrame", () => 0);
    void painted().then(() => (done = 2));
    await vi.advanceTimersByTimeAsync(PAINT_WAIT_MS - 1);
    expect(done).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(done).toBe(2);
    // Known by now: no second wait.
    void painted().then(() => (done = 3));
    await vi.advanceTimersByTimeAsync(0);
    expect(done).toBe(3);
  });
});

describe("the list of the first drawing", () => {
  it("has its backups when they are counted in time", async () => {
    const { service, listProfiles } = serviceWith(LIST_WAIT_MS - 50);
    const list = readFirstList(service);
    await vi.advanceTimersByTimeAsync(LIST_WAIT_MS - 50);
    expect(await list).toEqual({ rows: [row(5)], counted: null });
    expect(listProfiles).toHaveBeenCalledTimes(1);
  });

  it("does not wait for a slow disk: the backups come later", async () => {
    const { service, listProfiles } = serviceWith(5000);
    const list = readFirstList(service);
    await vi.advanceTimersByTimeAsync(LIST_WAIT_MS);
    const { rows, counted } = await list;
    expect(rows).toEqual([row(0)]);
    await vi.advanceTimersByTimeAsync(5000);
    expect(await counted).toEqual([row(5)]);
    expect(listProfiles).toHaveBeenCalledTimes(2);
  });

  it("uses the answer that was asked for already", async () => {
    const { service, listProfiles } = serviceWith(0);
    expect(await readFirstList(service, Promise.resolve([row(7)]))).toEqual({ rows: [row(7)], counted: null });
    expect(listProfiles).not.toHaveBeenCalled();
  });
});

describe("the pictures in view", () => {
  function picture(top: number, decode: () => Promise<void>) {
    const image = document.createElement("img");
    image.decode = decode;
    image.getBoundingClientRect = () => ({ top, bottom: top + 16 }) as DOMRect;
    document.body.append(image);
  }

  it("are waited for, a broken one too, not the ones further down", async () => {
    picture(10, async () => {});
    picture(40, () => Promise.reject(new Error("broken")));
    picture(window.innerHeight + 10, () => new Promise(() => {}));
    expect(await picturesInView()).toEqual({ ready: 2, all: 2 });
  });

  it("hold the window only for a moment", async () => {
    picture(10, async () => {});
    picture(40, () => new Promise(() => {}));
    const wait = picturesInView();
    await vi.advanceTimersByTimeAsync(PICTURES_WAIT_MS);
    expect(await wait).toEqual({ ready: 1, all: 2 });
  });
});
