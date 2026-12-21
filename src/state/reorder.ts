// SPDX-License-Identifier: GPL-3.0-or-later
import type { ListedTrack } from "./browse";

/** Where moved rows go: right before a row that stays, or to the very end of the list. */
export interface Place {
  before: ListedTrack | null;
}

/**
 * The place at `slot`, the number of rows above it. It is named by the first row from there on
 * that stays. Null when nothing would change, and when that row is not loaded: the end of the
 * loaded rows is not the end of the list.
 */
export function placeAt(
  rows: readonly ListedTrack[],
  moved: ReadonlySet<string>,
  slot: number,
  complete: boolean,
): Place | null {
  const isMoved = (index: number) => moved.has(rows[index]!.id);
  let next = Math.max(0, slot);
  while (next < rows.length && isMoved(next)) next += 1;
  const before = rows[next] ?? null;
  if (before === null && !complete) return null;
  let first = Math.min(next, rows.length);
  const end = first;
  while (first > 0 && isMoved(first - 1)) first -= 1;
  return end - first === moved.size ? null : { before };
}

/**
 * The place one row up or down. Rows that are not next to each other come together: before the
 * row above the first of them, or after the row below the last.
 */
export function stepPlace(
  rows: readonly ListedTrack[],
  moved: ReadonlySet<string>,
  direction: "up" | "down",
  complete: boolean,
): Place | null {
  if (direction === "up") {
    const first = rows.findIndex((row) => moved.has(row.id));
    return first < 0 ? null : placeAt(rows, moved, first - 1, complete);
  }
  let last = rows.length - 1;
  while (last >= 0 && !moved.has(rows[last]!.id)) last -= 1;
  return last < 0 ? null : placeAt(rows, moved, last + 2, complete);
}

/** The rows with the moved ones, in their order, at `place`. */
export function moveRows(rows: readonly ListedTrack[], moved: ReadonlySet<string>, place: Place): ListedTrack[] {
  const block = rows.filter((row) => moved.has(row.id));
  const rest = rows.filter((row) => !moved.has(row.id));
  const { before } = place;
  const at = before === null ? rest.length : rest.findIndex((row) => row.id === before.id);
  return at < 0 ? [...rows] : [...rest.slice(0, at), ...block, ...rest.slice(at)];
}
