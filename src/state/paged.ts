// SPDX-License-Identifier: GPL-3.0-or-later
import { create, type StoreApi, type UseBoundStore } from "zustand";
import { commandError, type CommandError } from "../ipc/invoke";
import { type Fetch, MAX_PAGE } from "../ipc/library";

export const PAGE_SIZE = MAX_PAGE;

export interface PagedList<T extends { id: string }> {
  items: T[];
  /** Rows the backend has returned so far; the next page starts here. */
  offset: number;
  complete: boolean;
  loading: boolean;
  error: CommandError | null;
  /** Changes whenever the list starts over, so answers for an older source are dropped. */
  generation: number;
  source: Fetch<T> | null;
  /** Replaces the source and loads its first page. */
  open: (source: Fetch<T>) => Promise<void>;
  /** Loads the next page unless one is on its way or the list is complete. */
  loadMore: () => Promise<void>;
  /**
   * Loads again as many rows as are shown, at least one page, and puts them in place at once:
   * counts that changed are updated and new rows appear, while the rows on screen, and the one
   * that holds the keyboard focus, stay until the new ones arrive.
   */
  refresh: () => Promise<void>;
}

export type PagedListStore<T extends { id: string }> = UseBoundStore<StoreApi<PagedList<T>>>;

/** `onPage` sees every page that arrives for the current source. */
export function createPagedList<T extends { id: string }>(onPage?: (items: T[]) => void): PagedListStore<T> {
  return create<PagedList<T>>((set, get) => ({
    items: [],
    offset: 0,
    complete: false,
    loading: false,
    error: null,
    stale: false,
    generation: 0,
    source: null,
    open: (source) => {
      set((state) => ({
        source,
        items: [],
        offset: 0,
        complete: false,
        loading: false,
        error: null,
        generation: state.generation + 1,
      }));
      return get().loadMore();
    },
    loadMore: async () => {
      const { source, loading, complete, offset, generation } = get();
      if (!source || loading || complete) {
        return;
      }
      set({ loading: true, error: null });
      try {
        const page = await source(PAGE_SIZE, offset);
        if (get().generation !== generation) {
          return;
        }
        const known = new Set(get().items.map((item) => item.id));
        // A track added with an older clock lands inside the list and shifts the rows after it
        // by one; the shifted row would come twice.
        const fresh = page.filter((item) => !known.has(item.id));
        set((state) => ({
          items: fresh.length > 0 ? [...state.items, ...fresh] : state.items,
          offset: state.offset + page.length,
          complete: page.length < PAGE_SIZE,
          loading: false,
        }));
        onPage?.(page);
      } catch (reason) {
        if (get().generation === generation) {
          set({ loading: false, error: commandError(reason) });
        }
      }
    },
    refresh: async () => {
      const { source, items } = get();
      if (!source) {
        return;
      }
      // A page on its way may predate the change; its answer is dropped.
      const generation = get().generation + 1;
      set({ generation, loading: true, error: null });
      const wanted = Math.max(items.length, 1);
      const rows: T[] = [];
      const seen = new Set<string>();
      let offset = 0;
      let last = false;
      try {
        while (!last && offset < wanted) {
          const page = await source(PAGE_SIZE, offset);
          if (get().generation !== generation) {
            return;
          }
          for (const item of page) {
            if (!seen.has(item.id)) {
              seen.add(item.id);
              rows.push(item);
            }
          }
          offset += page.length;
          last = page.length < PAGE_SIZE;
          onPage?.(page);
        }
        set({ items: rows, offset, complete: last, loading: false });
      } catch (reason) {
        if (get().generation === generation) {
          set({ loading: false, error: commandError(reason) });
        }
      }
    },
  }));
}
