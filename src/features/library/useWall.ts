// SPDX-License-Identifier: GPL-3.0-or-later
import { defaultRangeExtractor, type Range, useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useCallback, useLayoutEffect, useRef, useState } from "react";
import type { ListPlace } from "../../state/browse";
import { hasCommand } from "../../ui/keys";
import { onResize } from "../../ui/onResize";
import { useTabStop } from "../../ui/useTabStop";
import { remToPx } from "../../ui/useVirtualRows";

/** A tile is at least this wide; the tiles of a row share what is left. */
const TILE_REM = 10.5;
const GAP_REM = 1.5;
/** A narrow wall has smaller ones, so that it does not become a list of large pictures. */
const NARROW = { width: 40, tile: 8.5, gap: 1 };
/** What is below the cover of a tile, with the space to the next row, as in the stylesheet (`.tile`). */
const TEXT_REM = 4.75;

interface Columns {
  columns: number;
  /** Width of a tile and of the gap beside it, in pixels. */
  tile: number;
  gap: number;
}

export function columnsFor(width: number, rem: number): Columns {
  const narrow = width < NARROW.width * rem;
  const gap = (narrow ? NARROW.gap : GAP_REM) * rem;
  const least = (narrow ? NARROW.tile : TILE_REM) * rem;
  const columns = Math.max(1, Math.floor((width + gap) / (least + gap)));
  return { columns, tile: Math.max(0, (width - gap * (columns - 1)) / columns), gap };
}

/** Where a key leads from an album; null when it is not one of the keys that move. */
export function stepTile(
  { key }: Pick<KeyboardEvent, "key">,
  { index, count, columns, page }: { index: number; count: number; columns: number; page: number },
): number | null {
  const down = (rows: number) => {
    const lastRow = Math.floor((count - 1) / columns);
    const row = Math.min(lastRow, Math.floor(index / columns) + rows);
    return Math.min(count - 1, row * columns + (index % columns));
  };
  const up = (rows: number) => (index % columns) + Math.max(0, Math.floor(index / columns) - rows) * columns;
  switch (key) {
    case "ArrowRight":
      return Math.min(count - 1, index + 1);
    case "ArrowLeft":
      return Math.max(0, index - 1);
    case "ArrowDown":
      return down(1);
    case "ArrowUp":
      return up(1);
    case "PageDown":
      return down(page);
    case "PageUp":
      return up(page);
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/** Measured last. The wall comes back with it, or its place would be off until it is measured again. */
let knownWidth = 0;

interface WallOptions {
  /** The albums in their order. */
  ids: readonly string[];
  /** Height of what is above the tiles in the same scroller, in pixels. */
  margin: number;
  /** Where the wall was left: how far it was scrolled, and the album with the tab stop. */
  start: ListPlace;
}

/** Tiles in rows of which only the ones near the window are rendered, with one tab stop between them. */
export function useWall({ ids, margin, start }: WallOptions) {
  "use no memo";
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [first] = useState(start);
  const [rem] = useState(() => remToPx(1));
  const [width, setWidth] = useState(knownWidth);
  const { columns, tile, gap } = columnsFor(width, rem);
  const rowHeight = tile + TEXT_REM * rem;
  const [active, moveStop] = useTabStop(ids, ids[first.row] ?? null);
  const activeRow = Math.floor(active / columns);
  // Set by a key press and cleared once the tile has the focus; a re-render alone never moves it.
  const focusPending = useRef(false);

  const listRef = useCallback((element: HTMLElement | null) => {
    if (element === null) return;
    const measure = () => {
      knownWidth = element.clientWidth;
      setWidth(knownWidth);
    };
    measure();
    return onResize(element, measure);
  }, []);

  const estimateSize = useCallback(() => rowHeight, [rowHeight]);
  // The virtualizer measures every row again when the keys change.
  const getItemKey = useCallback((row: number) => row * rowHeight, [rowHeight]);
  const rangeExtractor = useCallback(
    (range: Range) => {
      const rows = defaultRangeExtractor(range);
      return rows.includes(activeRow) ? rows : [...rows, activeRow].sort((a, b) => a - b);
    },
    [activeRow],
  );
  const virtualizer = useVirtualizer({
    count: Math.ceil(ids.length / columns),
    getScrollElement: () => scrollRef.current,
    estimateSize,
    getItemKey,
    overscan: 2,
    rangeExtractor,
    initialOffset: first.offset,
    scrollMargin: margin,
    scrollPaddingStart: gap,
    scrollPaddingEnd: gap,
    useFlushSync: false,
  });

  // What the user scrolled to stays at the top when the tiles get another size: this album, not the
  // one that happens to begin its row then, or the wall would creep with every change of the columns.
  const top = useRef<{ index: number; within: number } | null>(null);
  const placed = useRef<number | null>(null);
  useLayoutEffect(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    if (top.current) {
      scroller.scrollTop = margin + (Math.floor(top.current.index / columns) + top.current.within) * rowHeight;
      placed.current = scroller.scrollTop;
      // The virtualizer would hear of it a frame later and leave the wall empty until then.
      scroller.dispatchEvent(new Event("scroll"));
    }
    const onScroll = () => {
      const offset = scroller.scrollTop;
      if (placed.current !== null && Math.abs(offset - placed.current) < 1) return;
      placed.current = null;
      const rows = (offset - margin) / rowHeight;
      top.current = rows > 0 ? { index: Math.floor(rows) * columns, within: rows % 1 } : null;
    };
    scroller.addEventListener("scroll", onScroll, { passive: true });
    return () => scroller.removeEventListener("scroll", onScroll);
  }, [columns, rowHeight, margin]);

  /** Focuses the tile with the tab stop without scrolling to it, at once or when it is rendered. */
  const focusActive = useCallback(() => {
    const element = scrollRef.current?.querySelector<HTMLElement>(`button[data-index="${active}"]`);
    element?.focus({ preventScroll: true });
    focusPending.current = element == null;
  }, [active]);
  useLayoutEffect(() => {
    if (focusPending.current) focusActive();
  });

  const setActive = useCallback(
    (index: number) => {
      const id = ids[index];
      if (id !== undefined) moveStop(id, index);
    },
    [ids, moveStop],
  );

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (hasCommand(event) || event.shiftKey || event.altKey) return;
    const page = Math.max(1, Math.floor((scrollRef.current?.clientHeight ?? 0) / rowHeight));
    const next = stepTile(event, { index: active, count: ids.length, columns, page });
    if (next === null) return;
    event.preventDefault();
    if (next === active) return;
    focusPending.current = true;
    setActive(next);
    virtualizer.scrollToIndex(Math.floor(next / columns), { align: "auto" });
  };

  return { scrollRef, listRef, virtualizer, columns, tile, gap, rowHeight, active, setActive, focusActive, onKeyDown };
}
