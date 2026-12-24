// The selection of the Home while the search hides some rows.

import { expect, test } from "vitest";
import type { ProfileRow } from "../api/types";
import { NO_SELECTION, visibleSelection } from "./ProfileListManager";

const rows = (...ids: string[]) => ids.map((id) => ({ id }) as ProfileRow);
const selection = { ids: ["a", "b", "c"], anchor: "a" };

test("only the selected rows on screen count", () => {
  expect(visibleSelection(rows("b", "c", "d"), selection)).toEqual({ ids: ["b", "c"], anchor: "b" });
  expect(visibleSelection(rows("a", "d"), selection)).toEqual({ ids: ["a"], anchor: "a" });
  expect(visibleSelection(rows("d"), selection)).toEqual(NO_SELECTION);
  expect(visibleSelection([], selection)).toEqual(NO_SELECTION);
});

test("with every row on screen the selection is the same as before", () => {
  expect(visibleSelection(rows("a", "b", "c", "d"), selection)).toBe(selection);
  expect(visibleSelection(rows("d"), NO_SELECTION)).toBe(NO_SELECTION);
});
