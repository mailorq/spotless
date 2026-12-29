// SPDX-License-Identifier: GPL-3.0-or-later
import { create, type StoreApi, type UseBoundStore } from "zustand";
import { commandError, type CommandError } from "../ipc/invoke";
import { type Fetch, MAX_PAGE } from "../ipc/library";

export const PAGE_SIZE = MAX_PAGE;

/** The part of a list that is loaded. */
export interface LoadedRows<T extends { id: string }> {
  items: T[];
  /** Rows the backend has returned so far; the next page starts here. */
  offset: number;
  complete: boolean;
}

export interface PagedList<T extends { id: string }> extends LoadedRows<T> {
  loading: boolean;
  error: CommandError | null;
  /** Changes whenever the rows on their way are outdated, so their answer is dropped. */
  generation: number;
  source: Fetch<T> | null;
  /** Replaces the source and loads its first page, or takes the rows of it that were read before. */
  open: (source: Fetch<T>, loaded?: LoadedRows<T>) => Promise<void>;
  /**
   * Loads the next page unless one is on its way or the list is complete. After a refresh that
   * failed it repeats the refresh, since the rows shown may be wrong.
   */
  loadMore: () => Promise<void>;
  /**
   * Loads every page that is left and puts them in place at once. False when a page failed or
   * the source was replaced in the meantime.
   */
  loadAll: () => Promise<boolean>;
  /**
   * Loads again as many rows as are shown, at least one page, and puts them in place at once:
   * counts that changed are updated and new rows appear, while the rows on screen, and the one
   * that holds the keyboard focus, stay until the new ones arrive.
   */
  refresh: () => Promise<void>;
  /**
   * Puts a change made in this window in place at once. Rows on their way may show the list
   * without it, so they are dropped and asked for again. `more` says that the change added rows
   * at the end that are not loaded. A list left without rows asks for the ones that follow.
   */
  edit: (change: (items: T[]) => T[], more?: boolean) => void;
}

export type PagedListStore<T extends { id: string }> = UseBoundStore<StoreApi<PagedList<T>>>;

/**
 * `onPage` sees the rows that arrive for the current source. A page is asked for only when
 * `settled` has nothing to wait for, so it never shows the list between two changes.
 */
export function createPagedList<T extends { id: string }>(
  onPage?: (items: T[]) => void,
  settled?: () => Promise<void> | null,
): PagedListStore<T> {
  return create<PagedList<T>>((set, get) => {
    let running: { kind: "page" | "all" | "refresh"; done: Promise<void> } | null = null;
    let refreshFailed = false;
    /** The ids of `items`, so that a page of a long list does not go through all rows before it. */
    let known: { items: T[]; ids: Set<string> } = { items: [], ids: new Set() };

    /** The rows from `start` up to `end` or the end of the list; null once they are outdated. */
    const read = async (source: Fetch<T>, start: number, end: number) => {
      const { generation } = get();
      const rows: T[] = [];
      let offset = start;
      let last = false;
      while (!last && offset < end) {
        for (let wait = settled?.() ?? null; wait !== null; wait = settled?.() ?? null) await wait;
        if (get().generation !== generation) return null;
        const page = await source(PAGE_SIZE, offset);
        if (get().generation !== generation) return null;
        for (const row of page) rows.push(row);
        offset += page.length;
        last = page.length < PAGE_SIZE;
      }
      return { rows, offset, last };
    };

    /** Reads rows and puts them after the ones loaded, or in their place when it starts at 0. */
    const load = (kind: "page" | "all" | "refresh", start: number, end: number): Promise<void> => {
      const { source, generation } = get();
      if (!source) return Promise.resolve();
      set({ loading: true, error: null });
      const done = read(source, start, end).then(
        (result) => {
          if (result === null) return;
          if (kind === "refresh") refreshFailed = false;
          const kept = start === 0 ? [] : get().items;
          const ids = known.items === kept ? known.ids : new Set(kept.map((item) => item.id));
          // A track added with an older clock lands inside the list and shifts the rows after it
          // by one; the shifted row would come twice.
          const fresh = result.rows.filter((item) => !ids.has(item.id) && ids.add(item.id));
          const items = fresh.length > 0 || start === 0 ? [...kept, ...fresh] : kept;
          known = { items, ids };
          set({
            items,
            offset: result.offset,
            complete: result.last,
            loading: false,
          });
          onPage?.(result.rows);
        },
        (reason) => {
          if (get().generation !== generation) return;
          if (kind === "refresh") refreshFailed = true;
          set({ loading: false, error: commandError(reason) });
        },
      );
      running = { kind, done };
      return done;
    };

    return {
      items: [],
      offset: 0,
      complete: false,
      loading: false,
      error: null,
      generation: 0,
      source: null,
      open: (source, loaded) => {
        const { items, offset, complete } = loaded ?? { items: [], offset: 0, complete: false };
        refreshFailed = false;
        set((state) => ({
          source,
          items,
          offset,
          complete,
          loading: false,
          error: null,
          generation: state.generation + 1,
        }));
        if (loaded === undefined) return get().loadMore();
        onPage?.(items);
        return Promise.resolve();
      },
      loadMore: () => {
        const { loading, complete, offset } = get();
        if (refreshFailed && !loading) return get().refresh();
        return loading || complete ? Promise.resolve() : load("page", offset, offset + 1);
      },
      loadAll: async () => {
        const { source } = get();
        if (!source) return false;
        // A change or a refresh drops what is read here, so it goes on until the end is reached.
        while (get().source === source && (refreshFailed || !get().complete)) {
          if (get().loading && running) await running.done;
          else await (refreshFailed ? get().refresh() : load("all", get().offset, Infinity));
          if (get().error !== null) return false;
        }
        return get().source === source;
      },
      refresh: () => {
        // A page on its way may predate the change; its answer is dropped.
        set((state) => ({ generation: state.generation + 1 }));
        return load("refresh", 0, Math.max(get().items.length, 1));
      },
      edit: (change, more = false) => {
        const { source, items, offset, complete, loading, generation } = get();
        if (!source) return;
        const next = change(items);
        set({
          items: next,
          offset: offset + next.length - items.length,
          complete: complete && !more,
          loading: false,
          generation: generation + 1,
        });
        const dropped = loading ? running?.kind : undefined;
        if (dropped === "refresh") void get().refresh();
        else if (dropped === "page" || (more && complete) || (next.length === 0 && items.length > 0)) {
          void get().loadMore();
        }
      },
    };
  });
}
