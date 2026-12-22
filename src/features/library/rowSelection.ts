// SPDX-License-Identifier: GPL-3.0-or-later
import type { KeyboardEvent, MouseEvent } from "react";
import type { ListedTrack } from "../../state/browse";
import {
  clearSelection,
  selectAll,
  selectedRows,
  selectOnly,
  selectTo,
  toggleSelected,
  useSelectionStore,
} from "../../state/selection";

/** Ctrl, or Cmd on macOS. */
export function hasCommand(event: { ctrlKey: boolean; metaKey: boolean }): boolean {
  return event.ctrlKey || event.metaKey;
}

/** A letter key by what it types, or by its place on a keyboard that types another alphabet. */
function isLetter(event: KeyboardEvent, letter: string): boolean {
  if (/^[a-z]$/i.test(event.key)) return event.key.toLowerCase() === letter;
  return event.code === `Key${letter.toUpperCase()}`;
}

/** A click selects one row; with Ctrl it adds or drops the row, with Shift it takes the range. */
export function selectByClick(id: string, event: MouseEvent) {
  if (event.shiftKey) selectTo(id, id);
  else if (hasCommand(event)) toggleSelected(id);
  else selectOnly(id);
}

/** Selects along with the keys that move the focus; with Ctrl alone only the focus moves. */
export function selectByMove(from: ListedTrack, to: ListedTrack, event: KeyboardEvent) {
  if (event.shiftKey) selectTo(to.id, from.id);
  else if (!hasCommand(event)) selectOnly(to.id);
}

/** The keys that change the selection and leave the focus where it is. Returns whether one was pressed. */
export function selectByKey(focused: ListedTrack, event: KeyboardEvent): boolean {
  if (event.altKey) return false;
  if (event.key === "Escape") {
    const { ids, selectingAll } = useSelectionStore.getState();
    if (ids.size === 0 && !selectingAll) return false;
    clearSelection();
  } else if (hasCommand(event) && !event.shiftKey && event.key === " ") {
    toggleSelected(focused.id);
  } else if (hasCommand(event) && !event.shiftKey && isLetter(event, "a")) {
    void selectAll();
  } else {
    return false;
  }
  event.preventDefault();
  return true;
}

/**
 * The rows a key acts on: the selection, or the focused row while nothing is selected. None
 * while every row is being selected, since the user means more than there is so far.
 */
export function targetRows(focused: ListedTrack): ListedTrack[] {
  if (useSelectionStore.getState().selectingAll) return [];
  const selected = selectedRows();
  return selected.length === 0 ? [focused] : selected;
}
