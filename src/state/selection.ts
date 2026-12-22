// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { type ListedTrack, useTrackList } from "./browse";

interface SelectionStore {
  /** Ids of the selected rows; only rows of the open view are ever here. */
  ids: ReadonlySet<string>;
  /** The row a range is measured from. */
  anchor: string | null;
  /** Every row is asked for, and the pages that are left are still loading. */
  selectingAll: boolean;
}

const NOTHING: SelectionStore = { ids: new Set(), anchor: null, selectingAll: false };

/** The selected rows of the open view. It empties when another view opens. */
export const useSelectionStore = create<SelectionStore>(() => NOTHING);

/** Every choice of the user ends a "select all" that is still loading. */
function select(ids: ReadonlySet<string>, anchor: string | null) {
  useSelectionStore.setState({ ids, anchor, selectingAll: false });
}

export function selectOnly(id: string) {
  select(new Set([id]), id);
}

export function toggleSelected(id: string) {
  const ids = new Set(useSelectionStore.getState().ids);
  if (!ids.delete(id)) ids.add(id);
  select(ids, id);
}

/** Selects the rows from the anchor, or from `start` while there is none, up to `id`. */
export function selectTo(id: string, start: string) {
  const rows = useTrackList.getState().items;
  const anchor = useSelectionStore.getState().anchor ?? start;
  const end = rows.findIndex((row) => row.id === id);
  if (end < 0) return;
  const from = rows.findIndex((row) => row.id === anchor);
  if (from < 0) {
    selectOnly(id);
    return;
  }
  const range = rows.slice(Math.min(from, end), Math.max(from, end) + 1);
  select(new Set(range.map((row) => row.id)), anchor);
}

/** Takes the rows selected so far as the choice while the rest of "select all" is still loading. */
export function settleSelection() {
  useSelectionStore.setState({ selectingAll: false });
}

export function clearSelection() {
  select(NOTHING.ids, null);
}

/** Selects every row of the view, after loading the ones that are left. */
export async function selectAll(): Promise<void> {
  const { source } = useTrackList.getState();
  if (!useTrackList.getState().complete) {
    useSelectionStore.setState({ selectingAll: true });
    const loaded = await useTrackList.getState().loadAll();
    if (useTrackList.getState().source !== source || !useSelectionStore.getState().selectingAll) return;
    if (!loaded) {
      useSelectionStore.setState({ selectingAll: false });
      return;
    }
  }
  const rows = useTrackList.getState().items;
  select(new Set(rows.map((row) => row.id)), useSelectionStore.getState().anchor ?? rows[0]?.id ?? null);
}

/** The rows with these ids, in the order of the list. */
export function pickRows(rows: readonly ListedTrack[], ids: ReadonlySet<string>): ListedTrack[] {
  return ids.size === 0 ? [] : rows.filter((row) => ids.has(row.id));
}

/** The selected rows in the order of the list, whatever the order they were chosen in. */
export function selectedRows(): ListedTrack[] {
  return pickRows(useTrackList.getState().items, useSelectionStore.getState().ids);
}

/** Drops rows that are gone, so no command is sent for them and the count stays true. */
function keepExisting(rows: readonly ListedTrack[]) {
  const { ids, anchor } = useSelectionStore.getState();
  if (ids.size === 0 && anchor === null) return;
  let found = 0;
  let anchored = anchor === null;
  for (const { id } of rows) {
    if (ids.has(id)) found += 1;
    if (id === anchor) anchored = true;
  }
  if (found === ids.size && anchored) return;
  useSelectionStore.setState({
    ids: found === ids.size ? ids : new Set(rows.flatMap(({ id }) => (ids.has(id) ? [id] : []))),
    anchor: anchored ? anchor : null,
  });
}

useTrackList.subscribe((list, before) => {
  if (list.source !== before.source) useSelectionStore.setState(NOTHING);
  else if (list.items !== before.items) keepExisting(list.items);
});
