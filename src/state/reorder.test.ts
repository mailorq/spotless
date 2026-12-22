// SPDX-License-Identifier: GPL-3.0-or-later
import { listed, track } from "../test-fixtures";
import { moveRows, placeAt, stepPlace } from "./reorder";

const rowsOf = (ids: string) => listed([...ids].map((id) => track(id)));
const setOf = (ids: string) => new Set(ids);

/** The order after moving `moved` to `slot`, or null when there is no such place. */
function drop(ids: string, moved: string, slot: number, complete = true): string | null {
  const rows = rowsOf(ids);
  const place = placeAt(rows, setOf(moved), slot, complete);
  return place && moveRows(rows, setOf(moved), place).map((row) => row.id).join("");
}

function step(ids: string, moved: string, direction: "up" | "down", complete = true): string | null {
  const rows = rowsOf(ids);
  const place = stepPlace(rows, setOf(moved), direction, complete);
  return place && moveRows(rows, setOf(moved), place).map((row) => row.id).join("");
}

describe("moving rows to a place", () => {
  it("puts a row or a block before the row at the slot, or at the end", () => {
    expect(drop("abcde", "d", 1)).toBe("adbce");
    expect(drop("abcde", "b", 4)).toBe("acdbe");
    expect(drop("abcde", "bc", 5)).toBe("adebc");
    expect(drop("abcde", "de", 0)).toBe("deabc");
  });

  it("brings rows that are apart together in their order", () => {
    expect(drop("abcdef", "ace", 3)).toBe("bacedf");
    expect(drop("abcdef", "af", 6)).toBe("bcdeaf");
  });

  it("finds no place where nothing would change", () => {
    expect(drop("abcde", "c", 2)).toBeNull();
    expect(drop("abcde", "c", 3)).toBeNull();
    expect(drop("abcde", "bcd", 3)).toBeNull();
    expect(drop("abcde", "e", 5)).toBeNull();
    expect(drop("abcde", "abcde", 2)).toBeNull();
    expect(placeAt([], new Set(), 0, true)).toBeNull();
  });

  it("does not take the last loaded row for the end of the list", () => {
    expect(drop("abc", "a", 3, false)).toBeNull();
    expect(drop("abc", "ac", 2, false)).toBeNull();
    expect(drop("abc", "a", 2, false)).toBe("bac");
  });

  it("matches a plain model for every set and slot of a short list", () => {
    const ids = "abcdef";
    for (let mask = 1; mask < 1 << ids.length; mask += 1) {
      const moved = [...ids].filter((_, index) => mask & (1 << index)).join("");
      for (let slot = 0; slot <= ids.length; slot += 1) {
        const above = [...ids.slice(0, slot)].filter((id) => !moved.includes(id));
        const below = [...ids.slice(slot)].filter((id) => !moved.includes(id));
        const expected = [...above, ...moved, ...below].join("");
        expect(drop(ids, moved, slot), `${moved} at ${slot}`).toBe(expected === ids ? null : expected);
      }
    }
  });
});

describe("moving rows by one", () => {
  it("moves a row or a block past its neighbour", () => {
    expect(step("abcde", "c", "up")).toBe("acbde");
    expect(step("abcde", "c", "down")).toBe("abdce");
    expect(step("abcde", "bc", "up")).toBe("bcade");
    expect(step("abcde", "bc", "down")).toBe("adbce");
    expect(step("abcde", "d", "down")).toBe("abced");
  });

  it("stops at both ends and brings rows that are apart together there", () => {
    expect(step("abcde", "ab", "up")).toBeNull();
    expect(step("abcde", "de", "down")).toBeNull();
    expect(step("abcde", "ac", "up")).toBe("acbde");
    expect(step("abcde", "ce", "down")).toBe("abdce");
  });

  it("waits at the last loaded row while more rows follow", () => {
    expect(step("abc", "b", "down", false)).toBeNull();
    expect(step("abc", "a", "down", false)).toBe("bac");
    expect(step("abc", "z", "down")).toBeNull();
    expect(step("abc", "z", "up")).toBeNull();
  });
});
