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
  /** A refresh came in while a page was on its way, which may predate the change. */
  stale: boolean;
  /** Changes whenever the list starts over, so answers for an older source are dropped. */
  generation: number;
  source: Fetch<T> | null;
  /** Replaces the source and loads its first page. */
  open: (source: Fetch<T>) => Promise<void>;
  /** Loads the next page unless one is on its way or the list is complete. */
  loadMore: () => Promise<void>;
  /**
   * Picks up what was added since the last page. Lists ordered by the time things were added
   * only grow at their end, and nothing is removed from the library, so the next page simply
   * continues after the rows that are already there.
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
        stale: false,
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
        const last = page.length < PAGE_SIZE;
        const again = last && get().stale;
        set((state) => ({
          items: fresh.length > 0 ? [...state.items, ...fresh] : state.items,
          offset: state.offset + page.length,
          complete: last && !again,
          loading: false,
          stale: false,
        }));
        onPage?.(page);
        if (again) {
          await get().loadMore();
        }
      } catch (reason) {
        if (get().generation === generation) {
          set({ loading: false, error: commandError(reason) });
        }
      }
    },
    refresh: async () => {
      const { source, complete, loading } = get();
      if (!source) {
        return;
      }
      if (loading) {
        set({ stale: true });
      } else if (complete) {
        set({ complete: false });
        await get().loadMore();
      }
    },
  }));
}
