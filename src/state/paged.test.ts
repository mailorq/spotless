// SPDX-License-Identifier: GPL-3.0-or-later
import { pagesOf, track, tracks } from "../test-fixtures";
import { createPagedList, PAGE_SIZE } from "./paged";

describe("paged list", () => {
  it("loads one page at a time until a short page ends the list", async () => {
    const source = pagesOf(tracks(PAGE_SIZE + 20));
    const onPage = vi.fn();
    const list = createPagedList(onPage);
    await list.getState().open(source);
    expect(source).toHaveBeenLastCalledWith(PAGE_SIZE, 0);
    expect(list.getState().items).toHaveLength(PAGE_SIZE);
    expect(list.getState().complete).toBe(false);
    await list.getState().loadMore();
    expect(source).toHaveBeenLastCalledWith(PAGE_SIZE, PAGE_SIZE);
    expect(list.getState().items).toHaveLength(PAGE_SIZE + 20);
    expect(list.getState().complete).toBe(true);
    await list.getState().loadMore();
    expect(source).toHaveBeenCalledTimes(2);
    expect(onPage).toHaveBeenCalledTimes(2);
  });

  it("never asks for a page twice at the same time", async () => {
    const source = pagesOf(tracks(PAGE_SIZE * 3));
    const list = createPagedList();
    await list.getState().open(source);
    await Promise.all([list.getState().loadMore(), list.getState().loadMore()]);
    expect(source).toHaveBeenCalledTimes(2);
  });

  it("drops the answer for a source that was replaced in the meantime", async () => {
    let answer: (items: ReturnType<typeof tracks>) => void = () => {};
    const slow = vi.fn(() => new Promise<ReturnType<typeof tracks>>((resolve) => (answer = resolve)));
    const list = createPagedList();
    const first = list.getState().open(slow);
    await list.getState().open(pagesOf([track("new")]));
    answer(tracks(3));
    await first;
    expect(list.getState().items.map((item) => item.id)).toEqual(["new"]);
  });

  it("keeps a row once when an insertion shifts it into the next page", async () => {
    const rows = tracks(PAGE_SIZE + 1);
    const source = vi.fn(async (limit: number, offset: number) =>
      offset === 0 ? rows.slice(0, limit) : [rows[PAGE_SIZE - 1]!, rows[PAGE_SIZE]!],
    );
    const list = createPagedList();
    await list.getState().open(source);
    await list.getState().loadMore();
    const ids = list.getState().items.map((item) => item.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids).toHaveLength(PAGE_SIZE + 1);
    expect(list.getState().offset).toBe(PAGE_SIZE + 2);
  });

  it("reports a failed page and loads it again on request", async () => {
    const source = vi.fn().mockRejectedValueOnce("storageFailed").mockResolvedValue([track("a")]);
    const list = createPagedList();
    await list.getState().open(source);
    expect(list.getState().error).toBe("storageFailed");
    expect(list.getState().loading).toBe(false);
    await list.getState().loadMore();
    expect(list.getState().error).toBeNull();
    expect(list.getState().items).toHaveLength(1);
  });

  it("picks up rows added after the list was complete", async () => {
    const rows = tracks(3);
    const list = createPagedList();
    await list.getState().open(pagesOf(rows));
    expect(list.getState().complete).toBe(true);
    rows.push(track("added"));
    await list.getState().refresh();
    expect(list.getState().items.map((item) => item.id)).toEqual(["t0", "t1", "t2", "added"]);
  });

  it("drops a page that was on its way when a change arrives", async () => {
    const rows = tracks(2);
    let release: () => void = () => {};
    let calls = 0;
    const source = vi.fn(async (limit: number, offset: number) => {
      const page = rows.slice(offset, offset + limit);
      calls += 1;
      if (calls === 1) await new Promise<void>((resolve) => (release = resolve));
      return page;
    });
    const list = createPagedList();
    const opening = list.getState().open(source);
    rows.push(track("late"));
    await list.getState().refresh();
    release();
    await opening;
    expect(list.getState().items.map((item) => item.id)).toEqual(["t0", "t1", "late"]);
    expect(list.getState().complete).toBe(true);
    expect(list.getState().loading).toBe(false);
  });

  it("updates rows in place and keeps them on screen while it loads again", async () => {
    const rows = tracks(PAGE_SIZE + 3);
    let release: () => void = () => {};
    let hold = false;
    const source = vi.fn(async (limit: number, offset: number) => {
      const page = rows.slice(offset, offset + limit);
      if (hold) await new Promise<void>((resolve) => (release = resolve));
      return page;
    });
    const list = createPagedList<ReturnType<typeof track>>();
    await list.getState().open(source);
    await list.getState().loadMore();
    expect(list.getState().complete).toBe(true);
    rows[1] = { ...rows[1]!, title: "Changed" };
    rows.push(track("added"));
    hold = true;
    const refreshing = list.getState().refresh();
    // Until the new rows arrive the old ones stay, and the list still counts as complete.
    expect(list.getState().items).toHaveLength(PAGE_SIZE + 3);
    expect(list.getState().complete).toBe(true);
    hold = false;
    release();
    await refreshing;
    expect(list.getState().items).toHaveLength(PAGE_SIZE + 4);
    expect(list.getState().items[1]?.title).toBe("Changed");
    expect(list.getState().items.at(-1)?.id).toBe("added");
    expect(list.getState().complete).toBe(true);
  });

  it("does nothing before a source is open", async () => {
    const list = createPagedList();
    await list.getState().loadMore();
    await list.getState().refresh();
    expect(list.getState().items).toEqual([]);
  });
});
