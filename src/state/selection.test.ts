// SPDX-License-Identifier: GPL-3.0-or-later
import { deferred, listed, pagesOf, track, tracks } from "../test-fixtures";
import { type ListedTrack, useTrackList } from "./browse";
import {
  clearSelection,
  selectAll,
  selectedRows,
  selectOnly,
  selectTo,
  toggleSelected,
  useSelectionStore,
} from "./selection";

const selected = () => selectedRows().map((row) => row.id).join(" ");
const state = () => useSelectionStore.getState();
const list = () => useTrackList.getState();

async function show(rows: ListedTrack[]) {
  const source = pagesOf(rows);
  await list().open(source);
  return source;
}

describe("selection", () => {
  beforeEach(async () => {
    await show(listed(tracks(8)));
  });

  it("keeps the order of the list, not of the clicks", () => {
    toggleSelected("t5");
    toggleSelected("t1");
    toggleSelected("t3");
    expect(selected()).toBe("t1 t3 t5");
    toggleSelected("t3");
    expect(selected()).toBe("t1 t5");
    selectOnly("t2");
    expect(selected()).toBe("t2");
    clearSelection();
    expect(selected()).toBe("");
  });

  it("measures a range from the anchor in both directions", () => {
    selectOnly("t3");
    selectTo("t5", "t0");
    expect(selected()).toBe("t3 t4 t5");
    selectTo("t1", "t0");
    expect(selected()).toBe("t1 t2 t3");
    toggleSelected("t6");
    selectTo("t7", "t0");
    expect(selected()).toBe("t6 t7");
  });

  it("starts a range at the given row while there is no anchor", () => {
    selectTo("t2", "t1");
    expect(selected()).toBe("t1 t2");
    selectTo("t3", "t2");
    expect(selected()).toBe("t1 t2 t3");
    selectTo("gone", "t0");
    expect(selected()).toBe("t1 t2 t3");
  });

  it("keeps only rows that still exist after the list changes", async () => {
    selectOnly("t4");
    selectTo("t6", "t4");
    const { ids } = state();
    list().edit((rows) => [...rows].reverse());
    expect(state().ids).toBe(ids);
    expect(selected()).toBe("t6 t5 t4");
    list().edit((rows) => rows.filter((row) => row.id !== "t4"));
    expect([...state().ids].sort()).toEqual(["t5", "t6"]);
    expect(state().anchor).toBeNull();
  });

  it("keeps only rows that a refresh brings back", async () => {
    const rows = listed(tracks(4));
    await show(rows);
    selectOnly("t1");
    selectTo("t2", "t1");
    rows.splice(1, 1, ...listed([track("new")]));
    await list().refresh();
    expect(selected()).toBe("t2");
  });

  it("empties when another view opens, also one with the same tracks", async () => {
    selectOnly("t4");
    await show(listed(tracks(8)));
    expect(state().ids.size).toBe(0);
    expect(state().anchor).toBeNull();
  });
});

describe("selecting every row", () => {
  it("selects at once what is loaded to the end", async () => {
    await show(listed(tracks(4)));
    void selectAll();
    expect(selected()).toBe("t0 t1 t2 t3");
    expect(state().selectingAll).toBe(false);
  });

  it("loads the pages that are left first and says that it is busy", async () => {
    const source = await show(listed(tracks(1200)));
    const all = selectAll();
    expect(state()).toMatchObject({ selectingAll: true });
    expect(state().ids.size).toBe(0);
    await all;
    expect(source).toHaveBeenCalledTimes(3);
    expect(state().ids.size).toBe(1200);
    expect(state().selectingAll).toBe(false);
  });

  it("gives way to a choice made while it loads", async () => {
    await show(listed(tracks(1200)));
    const all = selectAll();
    selectOnly("t3");
    await all;
    expect(selected()).toBe("t3");
  });

  it("stops at Escape, at a page that fails and when another view opens", async () => {
    const source = await show(listed(tracks(1200)));
    const cleared = selectAll();
    clearSelection();
    await cleared;
    expect(state().ids.size).toBe(0);

    await list().open(source);
    source.mockRejectedValueOnce("storageFailed");
    await selectAll();
    expect(state().ids.size).toBe(0);
    expect(state().selectingAll).toBe(false);

    const page = deferred<ListedTrack[]>();
    source.mockReturnValueOnce(page.promise);
    const left = selectAll();
    await show(listed(tracks(2)));
    page.resolve([]);
    await left;
    expect(state().ids.size).toBe(0);
    expect(state().selectingAll).toBe(false);
  });

  it("takes a hundred thousand rows", async () => {
    await show(listed(tracks(100_000)));
    await selectAll();
    expect(state().ids.size).toBe(100_000);
    expect(selectedRows()).toHaveLength(100_000);
    list().edit((rows) => rows.slice(1));
    expect(state().ids.size).toBe(99_999);
  });
});
