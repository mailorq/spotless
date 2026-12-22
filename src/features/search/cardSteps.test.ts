// SPDX-License-Identifier: GPL-3.0-or-later
import { stepCard } from "./cardSteps";

// Three columns: five albums in two rows, one artist, four playlists in two rows.
const from = (section: number, index: number, key: string) => stepCard([5, 1, 4], 3, { section, index }, key);

describe("the keys on found cards", () => {
  it("moves left and right within a kind and stops at its ends", () => {
    expect(from(0, 2, "ArrowRight")).toEqual({ section: 0, index: 3 });
    expect(from(0, 4, "ArrowRight")).toBeNull();
    expect(from(2, 0, "ArrowLeft")).toBeNull();
    expect(from(2, 3, "Home")).toEqual({ section: 2, index: 0 });
    expect(from(2, 0, "End")).toEqual({ section: 2, index: 3 });
  });

  it("moves down through the rows of a kind, then to the next kind, then to the tracks", () => {
    expect(from(0, 1, "ArrowDown")).toEqual({ section: 0, index: 4 });
    expect(from(0, 2, "ArrowDown")).toEqual({ section: 0, index: 4 });
    expect(from(0, 4, "ArrowDown")).toEqual({ section: 1, index: 0 });
    expect(from(1, 0, "ArrowDown")).toEqual({ section: 2, index: 0 });
    expect(from(2, 3, "ArrowDown")).toBe("below");
    // Two full rows below each other keep the column.
    expect(stepCard([3, 3], 3, { section: 0, index: 1 }, "ArrowDown")).toEqual({ section: 1, index: 1 });
  });

  it("moves up to the last row of the kind before, then to the field", () => {
    expect(from(2, 2, "ArrowUp")).toEqual({ section: 1, index: 0 });
    expect(from(1, 0, "ArrowUp")).toEqual({ section: 0, index: 3 });
    expect(from(0, 4, "ArrowUp")).toEqual({ section: 0, index: 1 });
    expect(from(0, 1, "ArrowUp")).toBe("above");
  });

  it("leaves other keys alone", () => {
    expect(from(0, 0, "a")).toBeNull();
  });
});
