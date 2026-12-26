// SPDX-License-Identifier: GPL-3.0-or-later
import { columnsFor, stepTile } from "./useWall";

describe("columnsFor", () => {
  it("fits as many tiles as there is room for and shares the rest between them", () => {
    expect(columnsFor(732, 16)).toEqual({ columns: 3, tile: 228, gap: 24 });
    expect(columnsFor(1224, 16)).toEqual({ columns: 6, tile: 184, gap: 24 });
  });

  it("has smaller tiles in a narrow window", () => {
    const { columns, tile, gap } = columnsFor(500, 16);
    expect({ columns, gap }).toEqual({ columns: 3, gap: 16 });
    expect(tile).toBeCloseTo(156, 0);
  });

  it("counts in the size of the text", () => {
    expect(columnsFor(1224, 32).columns).toBe(columnsFor(612, 16).columns);
  });

  it("keeps one column where not even one tile fits, or before anything is measured", () => {
    expect(columnsFor(100, 16)).toEqual({ columns: 1, tile: 100, gap: 16 });
    expect(columnsFor(0, 16)).toEqual({ columns: 1, tile: 0, gap: 16 });
  });
});

describe("stepTile", () => {
  /** Eleven albums in rows of four: 0-3, 4-7, 8-10. */
  const from = (index: number, key: string) => stepTile({ key }, { index, count: 11, columns: 4, page: 2 });

  it("goes to the neighbour, on to the next row and back", () => {
    expect(from(1, "ArrowRight")).toBe(2);
    expect(from(3, "ArrowRight")).toBe(4);
    expect(from(4, "ArrowLeft")).toBe(3);
    expect(from(0, "ArrowLeft")).toBe(0);
    expect(from(10, "ArrowRight")).toBe(10);
  });

  it("keeps the column up and down, and takes the last album where the last row is shorter", () => {
    expect(from(1, "ArrowDown")).toBe(5);
    expect(from(5, "ArrowUp")).toBe(1);
    expect(from(7, "ArrowDown")).toBe(10);
    expect(from(9, "ArrowDown")).toBe(9);
    expect(from(2, "ArrowUp")).toBe(2);
  });

  it("goes by pages, to the start and to the end", () => {
    expect(from(1, "PageDown")).toBe(9);
    expect(from(9, "PageUp")).toBe(1);
    expect(from(6, "Home")).toBe(0);
    expect(from(6, "End")).toBe(10);
    expect(from(6, "a")).toBeNull();
  });
});
