// SPDX-License-Identifier: GPL-3.0-or-later

export interface CardPlace {
  /** Which of the kinds that have cards. */
  section: number;
  index: number;
}

/**
 * Where a key leads from a card: another card, out of the cards, or nowhere. Left and right stay
 * within a kind; up and down go on to the next one and keep the column.
 *
 * `counts` holds the number of cards each kind shows, never 0.
 */
export function stepCard(
  counts: readonly number[],
  columns: number,
  { section, index }: CardPlace,
  key: string,
): CardPlace | "above" | "below" | null {
  const count = counts[section];
  if (count === undefined) return null;
  const column = index % columns;
  const lastRow = (cards: number) => Math.floor((cards - 1) / columns) * columns;
  switch (key) {
    case "ArrowRight":
      return index + 1 < count ? { section, index: index + 1 } : null;
    case "ArrowLeft":
      return index > 0 ? { section, index: index - 1 } : null;
    case "Home":
      return { section, index: 0 };
    case "End":
      return { section, index: count - 1 };
    case "ArrowDown": {
      if (index < lastRow(count)) return { section, index: Math.min(index + columns, count - 1) };
      const next = counts[section + 1];
      return next === undefined ? "below" : { section: section + 1, index: Math.min(column, next - 1) };
    }
    case "ArrowUp": {
      if (index >= columns) return { section, index: index - columns };
      const previous = counts[section - 1];
      if (previous === undefined) return "above";
      return { section: section - 1, index: Math.min(lastRow(previous) + column, previous - 1) };
    }
    default:
      return null;
  }
}
