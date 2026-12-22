// SPDX-License-Identifier: GPL-3.0-or-later
import { defaultRangeExtractor, type Range, useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useCallback, useLayoutEffect, useRef, useState } from "react";
import { hasCommand } from "./keys";

export interface VirtualRowsOptions {
  count: number;
  estimateSize: (index: number) => number;
  getItemKey: (index: number) => string | number;
  /** Rows that take the keyboard focus; headings and placeholders are skipped. */
  focusable?: (index: number) => boolean;
  overscan?: number;
  /** Where the list was left: how far it was scrolled, in pixels, and the row with the tab stop. */
  start?: { offset: number; row: number };
  /** Height of what is above the rows in the same scroller, in pixels; the offsets of the rows include it. */
  margin?: number;
  /** Height of what stays over the top of the scroller, in pixels, so that a row never hides under it. */
  cover?: number;
  /**
   * Follows the keys that move the focus, for a list whose rows are selected. Ctrl (Cmd on
   * macOS) with these keys is left alone unless the list has this.
   */
  onMove?: (from: number, to: number, event: KeyboardEvent<HTMLElement>) => void;
}

/** The row that takes the tab stop. */
interface Wanted {
  index: number;
  /** Follows the row when others come or go above it; null until a render has found it at `index`. */
  key: string | number | null;
}

const always = () => true;
const TOP = { offset: 0, row: 0 };

/**
 * Row heights are set in rem so they follow the text size; the virtualizer needs pixels.
 * Page zoom scales both alike, so this only changes with the root font size.
 */
export function remToPx(rem: number): number {
  const root = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
  return rem * (Number.isFinite(root) && root > 0 ? root : 16);
}

/** Where the wanted row is now; the row that took its place when it is gone. */
function locate({ index, key }: Wanted, count: number, keyOf: (index: number) => string | number): number {
  if (key === null || (index < count && keyOf(index) === key)) return index;
  for (let other = 0; other < count; other += 1) {
    if (keyOf(other) === key) return other;
  }
  return index;
}

function nearest(index: number, count: number, focusable: (index: number) => boolean): number {
  for (let next = Math.max(0, index); next < count; next += 1) {
    if (focusable(next)) return next;
  }
  for (let next = Math.min(index, count) - 1; next >= 0; next -= 1) {
    if (focusable(next)) return next;
  }
  return -1;
}

/**
 * A virtualized list with one tab stop: the arrow keys, Home, End and the page keys move the
 * focus between rows, and the row that holds the focus stays rendered while it is scrolled
 * out of view, so the focus never falls back to the page.
 */
export function useVirtualRows({
  count,
  estimateSize,
  getItemKey,
  focusable = always,
  overscan = 6,
  start = TOP,
  margin = 0,
  cover = 0,
  onMove,
}: VirtualRowsOptions) {
  "use no memo";
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [wanted, setWanted] = useState<Wanted>({ index: start.row, key: null });
  // Set by a key press and cleared once the row has the focus; a re-render alone never moves it.
  const focusPending = useRef(false);
  const active = nearest(Math.min(locate(wanted, count, getItemKey), count - 1), count, focusable);
  const activeKey = active < 0 ? null : getItemKey(active);
  if (activeKey !== null && (wanted.index !== active || wanted.key !== activeKey)) {
    setWanted({ index: active, key: activeKey });
  }

  const rangeExtractor = useCallback(
    (range: Range) => {
      const indexes = defaultRangeExtractor(range);
      if (active >= 0 && !indexes.includes(active)) {
        indexes.push(active);
        indexes.sort((a, b) => a - b);
      }
      return indexes;
    },
    [active],
  );

  const virtualizer = useVirtualizer({
    count,
    getScrollElement: () => scrollRef.current,
    estimateSize,
    getItemKey,
    overscan,
    rangeExtractor,
    initialOffset: start.offset,
    scrollMargin: margin,
    scrollPaddingStart: cover,
    useFlushSync: false,
  });

  const focusRendered = useCallback((): boolean => {
    const row = scrollRef.current?.querySelector<HTMLElement>(`.virtual > [data-index="${active}"]`);
    row?.focus({ preventScroll: true });
    return row != null;
  }, [active]);

  useLayoutEffect(() => {
    if (focusPending.current && focusRendered()) focusPending.current = false;
  });

  const focusRow = useCallback(
    (index: number) => {
      focusPending.current = true;
      // The caller may have changed the rows a moment ago, so the key is that of the next render.
      setWanted({ index, key: null });
      virtualizer.scrollToIndex(index, { align: "auto" });
    },
    [virtualizer],
  );

  /**
   * Focuses the row that takes the tab stop, wherever it is, without scrolling to it. At once when
   * it is rendered: a dialog that opens next returns the focus to what has it by then.
   */
  const focusActive = useCallback(() => {
    if (focusRendered()) return;
    focusPending.current = true;
    setWanted((current) => ({ ...current }));
  }, [focusRendered]);

  /** Follows clicks and Tab, which move the focus without the keys below. */
  const setActive = useCallback((index: number) => {
    setWanted((current) => (current.index === index ? current : { index, key: null }));
  }, []);
  /** Gives the tab stop to the first row of a list whose rows are about to be other ones. */
  const resetActive = useCallback(() => setWanted({ index: 0, key: null }), []);

  const step = (from: number, delta: number): number => {
    const target = Math.min(count - 1, Math.max(0, from + delta));
    const direction = delta >= 0 ? 1 : -1;
    for (let next = target; next >= 0 && next < count; next += direction) {
      if (focusable(next)) return next;
    }
    for (let next = target - direction; next !== from && next >= 0 && next < count; next -= direction) {
      if (focusable(next)) return next;
    }
    return from;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (active < 0 || event.altKey || (hasCommand(event) && !onMove)) return;
    const height = (scrollRef.current?.clientHeight ?? 0) - cover;
    const visible = Math.max(1, Math.floor(height / estimateSize(active)) - 1);
    let next: number;
    switch (event.key) {
      case "ArrowDown":
        next = step(active, 1);
        break;
      case "ArrowUp":
        next = step(active, -1);
        break;
      case "PageDown":
        next = step(active, visible);
        break;
      case "PageUp":
        next = step(active, -visible);
        break;
      case "Home":
        next = step(0, 0);
        break;
      case "End":
        next = step(count - 1, 0);
        break;
      default:
        return;
    }
    event.preventDefault();
    onMove?.(active, next, event);
    focusRow(next);
  };

  return {
    scrollRef,
    virtualizer,
    /** The row that takes the tab stop, or -1 for an empty list. */
    active,
    focusRow,
    focusActive,
    setActive,
    resetActive,
    onKeyDown,
  };
}
