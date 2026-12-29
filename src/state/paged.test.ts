// SPDX-License-Identifier: GPL-3.0-or-later
import { deferred, pagesOf, track, tracks } from "../test-fixtures";
import { createPagedList, PAGE_SIZE } from "./paged";

const ids = (list: ReturnType<typeof createPagedList<ReturnType<typeof track>>>) =>
  list.getState().items.map((item) => item.id);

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

  it("starts with rows that were read before and goes on where they end", async () => {
    const late = deferred<ReturnType<typeof tracks>>();
    const rows = tracks(PAGE_SIZE + 2);
    const source = pagesOf(rows);
    const onPage = vi.fn();
    const list = createPagedList<ReturnType<typeof track>>(onPage);
    const first = list.getState().open(() => late.promise);
    const items = rows.slice(0, PAGE_SIZE);
    await list.getState().open(source, { items, offset: PAGE_SIZE, complete: false });
    expect(source).not.toHaveBeenCalled();
    expect(onPage).toHaveBeenCalledWith(items);
    late.resolve([track("late")]);
    await first;
    expect(list.getState().items).toBe(items);
    await list.getState().loadMore();
    expect(source).toHaveBeenCalledExactlyOnceWith(PAGE_SIZE, PAGE_SIZE);
    expect(ids(list)).toEqual(rows.map((row) => row.id));
    expect(list.getState().complete).toBe(true);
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

  it.each(["loadMore", "loadAll"] as const)("repeats a refresh that failed with %s, also when the list is complete", async (retry) => {
    const rows = tracks(3);
    const source = pagesOf(rows);
    const list = createPagedList<ReturnType<typeof track>>();
    await list.getState().open(source);
    rows.push(track("added"));
    source.mockRejectedValueOnce("storageFailed");
    await list.getState().refresh();
    expect(list.getState().error).toBe("storageFailed");
    await list.getState()[retry]();
    expect(list.getState().error).toBeNull();
    expect(ids(list)).toEqual(["t0", "t1", "t2", "added"]);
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
    list.getState().edit(() => tracks(1));
    expect(await list.getState().loadAll()).toBe(false);
    expect(list.getState().items).toEqual([]);
  });
});

describe("paged list loaded to its end", () => {
  it("reads the pages that are left and puts them in place once", async () => {
    const source = pagesOf(tracks(PAGE_SIZE * 3 + 7));
    const onPage = vi.fn();
    const list = createPagedList(onPage);
    await list.getState().open(source);
    const sizes: number[] = [];
    const stop = list.subscribe((state) => sizes.push(state.items.length));
    expect(await list.getState().loadAll()).toBe(true);
    stop();
    expect(source).toHaveBeenCalledTimes(4);
    expect(new Set(sizes)).toEqual(new Set([PAGE_SIZE, PAGE_SIZE * 3 + 7]));
    expect(onPage).toHaveBeenCalledTimes(2);
    expect(await list.getState().loadAll()).toBe(true);
    expect(source).toHaveBeenCalledTimes(4);
  });

  it("goes on after a page that was on its way and after a refresh that drops its rows", async () => {
    const rows = tracks(PAGE_SIZE * 2 + 1);
    const list = createPagedList<ReturnType<typeof track>>();
    await list.getState().open(pagesOf(rows));
    void list.getState().loadMore();
    const all = list.getState().loadAll();
    rows.push(track("added"));
    void list.getState().refresh();
    expect(await all).toBe(true);
    expect(ids(list)).toEqual(rows.map((row) => row.id));
  });

  it("says no when a page fails or another list is opened", async () => {
    const source = pagesOf(tracks(PAGE_SIZE + 1));
    const list = createPagedList<ReturnType<typeof track>>();
    await list.getState().open(source);
    source.mockRejectedValueOnce("storageFailed");
    expect(await list.getState().loadAll()).toBe(false);
    expect(list.getState()).toMatchObject({ error: "storageFailed", loading: false });
    expect(list.getState().items).toHaveLength(PAGE_SIZE);

    const slow = deferred<ReturnType<typeof tracks>>();
    source.mockReturnValueOnce(slow.promise);
    const all = list.getState().loadAll();
    await list.getState().open(pagesOf([track("other")]));
    slow.resolve(tracks(1));
    expect(await all).toBe(false);
    expect(ids(list)).toEqual(["other"]);
  });
});

describe("changes made in the window", () => {
  /** A backend list whose pages show it as it was when they were asked for. */
  async function opened(count: number) {
    const rows = tracks(count);
    const source = pagesOf(rows);
    const list = createPagedList<ReturnType<typeof track>>();
    await list.getState().open(source);
    return { rows, source, list };
  }

  it("shows a change at once and goes on from the row after the ones loaded", async () => {
    const { rows, source, list } = await opened(PAGE_SIZE + 3);
    rows.splice(1, 2);
    list.getState().edit((items) => items.filter((item) => item.id !== "t1" && item.id !== "t2"));
    expect(list.getState().items).toHaveLength(PAGE_SIZE - 2);
    await list.getState().loadMore();
    expect(source).toHaveBeenLastCalledWith(PAGE_SIZE, PAGE_SIZE - 2);
    expect(ids(list)).toEqual(rows.map((row) => row.id));
    expect(list.getState().complete).toBe(true);
  });

  it("takes a row back that a change removed and a later page brings again", async () => {
    const list = createPagedList<ReturnType<typeof track>>();
    const first = tracks(PAGE_SIZE);
    const source = vi.fn(async (_limit: number, offset: number) => (offset === 0 ? first : [first[0]!, track("last")]));
    await list.getState().open(source);
    list.getState().edit((items) => items.slice(1));
    await list.getState().loadMore();
    expect(ids(list)).toHaveLength(PAGE_SIZE + 1);
    expect(ids(list).slice(-2)).toEqual([first[0]!.id, "last"]);
  });

  it("drops a page that was asked for before the change and asks for it again", async () => {
    const { rows, source, list } = await opened(PAGE_SIZE + 3);
    const old = deferred<ReturnType<typeof tracks>>();
    const again = deferred<ReturnType<typeof tracks>>();
    source.mockReturnValueOnce(old.promise).mockReturnValueOnce(again.promise);
    const loading = list.getState().loadMore();
    // Read after the row was gone, the page that starts at 500 has lost the row that took 499.
    rows.shift();
    list.getState().edit((items) => items.slice(1));
    old.resolve(rows.slice(PAGE_SIZE));
    await loading;
    again.resolve(rows.slice(PAGE_SIZE - 1));
    await list.getState().loadAll();
    expect(ids(list)).toEqual(rows.map((row) => row.id));
    expect(source).toHaveBeenLastCalledWith(PAGE_SIZE, PAGE_SIZE - 1);
  });

  it("starts a refresh over when a change comes before its answer", async () => {
    const { rows, source, list } = await opened(3);
    const old = deferred<ReturnType<typeof tracks>>();
    source.mockReturnValueOnce(old.promise);
    const refreshing = list.getState().refresh();
    const before = [...rows];
    rows.reverse();
    rows[0] = { ...rows[0]!, title: "Changed" };
    list.getState().edit((items) => [...items].reverse());
    old.resolve(before);
    await refreshing;
    await vi.waitFor(() => expect(list.getState().loading).toBe(false));
    expect(ids(list)).toEqual(["t2", "t1", "t0"]);
    expect(list.getState().items[0]?.title).toBe("Changed");
  });

  it("loads rows a change added at the end only when the list was complete", async () => {
    const { rows, source, list } = await opened(2);
    rows.push(track("added"));
    list.getState().edit((items) => items, true);
    await vi.waitFor(() => expect(ids(list)).toEqual(["t0", "t1", "added"]));
    expect(source).toHaveBeenLastCalledWith(PAGE_SIZE, 2);
    expect(list.getState().complete).toBe(true);

    const long = await opened(PAGE_SIZE * 2);
    long.list.getState().edit((items) => items, true);
    expect(long.source).toHaveBeenCalledTimes(1);
  });

  it("asks for the rows that follow when a change leaves none, but not of a complete list", async () => {
    const rows = tracks(PAGE_SIZE + 2);
    const source = pagesOf(rows);
    const list = createPagedList<ReturnType<typeof track>>();
    await list.getState().open(source);
    rows.splice(0, PAGE_SIZE);
    list.getState().edit(() => []);
    await vi.waitFor(() => expect(list.getState().items).toEqual(rows));
    expect(source).toHaveBeenLastCalledWith(PAGE_SIZE, 0);
    list.getState().edit(() => []);
    expect(list.getState()).toMatchObject({ loading: false, complete: true });
    expect(source).toHaveBeenCalledTimes(2);
  });

  it("asks for pages only between changes", async () => {
    let change: ReturnType<typeof deferred<void>> | null = deferred<void>();
    const source = pagesOf(tracks(2));
    const list = createPagedList<ReturnType<typeof track>>(undefined, () => change?.promise ?? null);
    const opening = list.getState().open(source);
    const first = change;
    change = deferred<void>();
    const second = change;
    first.resolve();
    await first.promise;
    // Edits while it waits cost no extra request: only the last one is still wanted.
    list.getState().edit((items) => items);
    list.getState().edit((items) => items);
    expect(source).not.toHaveBeenCalled();
    change = null;
    second.resolve();
    await opening;
    await vi.waitFor(() => expect(list.getState().complete).toBe(true));
    expect(source).toHaveBeenCalledTimes(1);
  });
});
