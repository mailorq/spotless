// SPDX-License-Identifier: GPL-3.0-or-later
import { type KeyboardEvent, useCallback } from "react";
import { useT } from "../../i18n";
import { type ListedTrack, useTrackList } from "../../state/browse";
import { useNoticeStore } from "../../state/notices";
import { moveInPlaylist, removeFromPlaylist } from "../../state/playlists";
import { type Place, placeAt, stepPlace } from "../../state/reorder";
import { selectedRows, useSelectionStore } from "../../state/selection";
import { hasCommand } from "../../ui/keys";
import { targetRows } from "./rowSelection";

const indexOf = (id: string) => useTrackList.getState().items.findIndex((row) => row.id === id);

/**
 * Removes and moves rows of the open playlist. The focus never leaves the list while it has
 * rows, and what happened is read out.
 */
export function usePlaylistEditing(playlist: string, focusRow: (index: number) => void) {
  const { t, tn, num } = useT();
  const announce = useNoticeStore((store) => store.announce);

  /** The focus goes to the row that takes the place of the first one. */
  const remove = useCallback(
    (rows: readonly ListedTrack[]) => {
      const [first] = rows;
      if (!first) return;
      const place = indexOf(first.id);
      void removeFromPlaylist(playlist, rows);
      announce(tn("playlist.removed", rows.length));
      if (useTrackList.getState().items.length > 0) focusRow(place);
      else document.getElementById("main")?.focus();
    },
    [playlist, focusRow, announce, tn],
  );

  /** The focus stays on the row that had it, wherever that is now. */
  const move = useCallback(
    (rows: readonly ListedTrack[], place: Place, focused: ListedTrack) => {
      const [first] = rows;
      if (!first) return;
      void moveInPlaylist(playlist, rows, place);
      const { items, complete } = useTrackList.getState();
      const start = indexOf(first.id);
      const kept = indexOf(focused.id);
      focusRow(kept < 0 ? start : kept);
      const position = num(start + 1);
      announce(
        complete
          ? tn("playlist.moved", rows.length, { position, total: num(items.length) })
          : tn("playlist.movedTo", rows.length, { position }),
      );
    },
    [playlist, focusRow, announce, tn, num],
  );

  const step = (focused: ListedTrack, direction: "up" | "down") => {
    const rows = targetRows(focused);
    if (rows.length === 0) return;
    const { items, complete } = useTrackList.getState();
    const place = stepPlace(items, new Set(rows.map((row) => row.id)), direction, complete);
    if (place) move(rows, place, focused);
    else if (direction === "up") announce(t("playlist.atStart"));
    else announce(complete ? t("playlist.atEnd") : t("library.loadingMore"));
  };

  /** Drops the selected rows at a slot of the list; `grabbed` is the one under the pointer. */
  const drop = (slot: number, grabbed: ListedTrack) => {
    const { items, complete } = useTrackList.getState();
    const { ids } = useSelectionStore.getState();
    const place = placeAt(items, ids, slot, complete);
    if (place) move(selectedRows(), place, grabbed);
  };

  /** Alt with the arrow keys moves, Delete removes. Returns whether one of them was pressed. */
  const onKey = (focused: ListedTrack, event: KeyboardEvent): boolean => {
    if (hasCommand(event) || event.shiftKey) return false;
    if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      step(focused, event.key === "ArrowUp" ? "up" : "down");
    } else if (!event.altKey && event.key === "Delete") {
      // A held key would go on removing the rows that take the place.
      if (!event.repeat) remove(targetRows(focused));
    } else {
      return false;
    }
    event.preventDefault();
    return true;
  };

  return { remove, drop, onKey };
}
