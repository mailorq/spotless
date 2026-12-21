// SPDX-License-Identifier: GPL-3.0-or-later
import { defaultRangeExtractor, type Range, useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useCallback, useLayoutEffect, useReducer, useRef, useState } from "react";

export interface VirtualRowsOptions {
  count: number;
  estimateSize: (index: number) => number;
  getItemKey: (index: number) => string | number;
  /** Rows that take the keyboard focus; headings and placeholders are skipped. */
  focusable?: (index: number) => boolean;
  overscan?: number;
  /**
   * Follows the keys that move the focus, for a list whose rows are selected. Ctrl (Cmd on
   * macOS) with these keys is left alone unless the list has this.
   */
  onMove?: (from: number, to: number, event: KeyboardEvent<HTMLElement>) => void;
}

const always = () => true;

/**
 * Row heights are set in rem so they follow the text size; the virtualizer needs pixels.
 * Page zoom scales both alike, so this only changes with the root font size.
 */
export function remToPx(rem: number): number {
  const root = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
  return rem * (Number.isFinite(root) && root > 0 ? root : 16);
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
  onMove,
}: VirtualRowsOptions) {
  "use no memo";
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [wanted, setWanted] = useState(0);
  const [, render] = useReducer((renders: number) => renders + 1, 0);
  // Set by a key press and cleared once the row has the focus; a re-render alone never moves it.
  const focusPending = useRef(false);
  const active = nearest(Math.min(wanted, count - 1), count, focusable);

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
    useFlushSync: false,
  });

  useLayoutEffect(() => {
    if (!focusPending.current) return;
    const row = scrollRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    if (row) {
      focusPending.current = false;
      row.focus({ preventScroll: true });
    }
  });

  const focusRow = useCallback(
    (index: number) => {
      focusPending.current = true;
      setWanted(index);
      // The same index can be another row by now, and only a render moves the focus to it.
      render();
      virtualizer.scrollToIndex(index, { align: "auto" });
    },
    [virtualizer],
  );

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
    if (active < 0 || event.altKey || ((event.ctrlKey || event.metaKey) && !onMove)) return;
    const visible = Math.max(1, Math.floor((scrollRef.current?.clientHeight ?? 0) / estimateSize(active)) - 1);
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
    /** Follows clicks and Tab, which move the focus without the keys above. */
    setActive: setWanted,
    onKeyDown,
  };
}
