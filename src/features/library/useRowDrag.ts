// SPDX-License-Identifier: GPL-3.0-or-later
import { type PointerEvent as ReactPointerEvent, type RefObject, useEffect, useRef, useState } from "react";

/** How far the pointer moves before a press becomes a drag, so a click still selects. */
const THRESHOLD_PX = 5;
/** The list scrolls while the pointer is this near to its edge, faster the nearer it is. */
const EDGE_PX = 56;
const MAX_SPEED_PX_PER_MS = 1.2;

interface RowDragOptions {
  scrollRef: RefObject<HTMLElement | null>;
  /** Holds the rows from top to bottom, inside of the scroll container. */
  rowsRef: RefObject<HTMLElement | null>;
  /** Height of what stays over the top of the scroll container, in pixels. */
  cover: number;
  /** Every row has this height, in pixels. */
  rowHeight: number;
  /** Rows that can be dropped between. */
  count: number;
  /** A press became a drag of the row with this index. */
  onStart: (index: number) => void;
  /**
   * Dropped at `slot`, the number of rows above that place. A pointer above or below the list
   * counts for the nearest row in sight; beside it nothing is dropped.
   */
  onDrop: (slot: number) => void;
}

/** Pixels to scroll per millisecond for a pointer at `y` in a container from `top` to `bottom`. */
export function scrollSpeed(y: number, top: number, bottom: number): number {
  const up = Math.min(1, Math.max(0, (top + EDGE_PX - y) / EDGE_PX));
  const down = Math.min(1, Math.max(0, (y - bottom + EDGE_PX) / EDGE_PX));
  return (down - up) * MAX_SPEED_PX_PER_MS;
}

/** The click that follows the end of a drag would select the row under the pointer. */
function swallowClick() {
  const swallow = (event: MouseEvent) => {
    event.stopPropagation();
    event.preventDefault();
  };
  window.addEventListener("click", swallow, { capture: true, once: true });
  setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
}

/** The same for a drag that ended while the button is still down. */
function swallowClickOnRelease() {
  const release = () => {
    window.removeEventListener("pointerdown", forget, { capture: true });
    swallowClick();
  };
  const forget = () => window.removeEventListener("pointerup", release, { capture: true });
  window.addEventListener("pointerup", release, { capture: true, once: true });
  window.addEventListener("pointerdown", forget, { capture: true, once: true });
}

/** Dragging of rows by mouse or pen. A touch scrolls the list instead. */
export function useRowDrag({ scrollRef, rowsRef, cover, rowHeight, count, onStart, onDrop }: RowDragOptions) {
  const [dragging, setDragging] = useState(false);
  /** The place under the pointer; null while it is beside the list. */
  const [slot, setSlot] = useState<number | null>(null);
  /** Follows the pointer; moved directly, so that no row renders for it. */
  const chipRef = useRef<HTMLDivElement>(null);
  const end = useRef<(() => void) | null>(null);
  const rowCount = useRef(count);

  useEffect(() => {
    rowCount.current = count;
  }, [count]);
  useEffect(() => () => end.current?.(), []);

  const onPointerDown = (event: ReactPointerEvent<HTMLElement>) => {
    const scroller = scrollRef.current;
    const target = event.target as Element;
    const row = target.closest<HTMLElement>("[data-index]");
    if (!scroller || !row || event.button !== 0 || event.pointerType === "touch" || target.closest("button")) return;
    if (event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) return;
    end.current?.();

    const { pointerId } = event;
    const index = Number(row.dataset.index);
    const start = { x: event.clientX, y: event.clientY };
    const pointer = { ...start };
    let started = false;
    let frame = 0;
    let lastFrame = 0;
    let current: number | null = null;

    /** Where rows are in sight. */
    const sight = () => {
      const { left, right, top, bottom } = scroller.getBoundingClientRect();
      return { left, right, top: top + cover, bottom };
    };
    const follow = () => {
      const { left, right, top, bottom } = sight();
      const firstRow = rowsRef.current?.getBoundingClientRect().top ?? 0;
      const above = Math.round((Math.min(bottom, Math.max(top, pointer.y)) - firstRow) / rowHeight);
      current = pointer.x < left || pointer.x > right ? null : Math.min(rowCount.current, Math.max(0, above));
      setSlot(current);
      if (chipRef.current) chipRef.current.style.transform = `translate(${pointer.x}px, ${pointer.y}px)`;
    };
    // Runs on every frame, since the wheel also moves the rows under a pointer that rests.
    const tick = (now: number) => {
      const { top, bottom } = sight();
      const elapsed = Math.min(50, Math.max(0, now - lastFrame));
      if (current !== null) scroller.scrollTop += scrollSpeed(pointer.y, top, bottom) * elapsed;
      lastFrame = now;
      follow();
      frame = requestAnimationFrame(tick);
    };
    const stop = (released: boolean) => {
      cancelAnimationFrame(frame);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", onKeyDown, true);
      end.current = null;
      if (!started) return;
      if (scroller.hasPointerCapture?.(pointerId)) scroller.releasePointerCapture(pointerId);
      setDragging(false);
      setSlot(null);
      if (released) swallowClick();
      else swallowClickOnRelease();
    };
    const cancel = () => stop(false);
    const onMove = (move: PointerEvent) => {
      if (move.pointerId !== pointerId) return;
      pointer.x = move.clientX;
      pointer.y = move.clientY;
      if (!started) {
        if (Math.hypot(pointer.x - start.x, pointer.y - start.y) < THRESHOLD_PX) return;
        started = true;
        setDragging(true);
        // Keeps the events coming when the pointer leaves the window.
        scroller.setPointerCapture?.(pointerId);
        onStart(index);
        lastFrame = performance.now();
        frame = requestAnimationFrame(tick);
      }
      follow();
    };
    const onUp = (up: PointerEvent) => {
      if (up.pointerId !== pointerId) return;
      const dropped = started ? current : null;
      stop(true);
      if (dropped !== null) onDrop(dropped);
    };
    const onKeyDown = (key: KeyboardEvent) => {
      if (!started) return;
      // The keys of the list would change the rows that are being dragged.
      key.preventDefault();
      key.stopPropagation();
      if (key.key === "Escape") cancel();
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", onKeyDown, true);
    end.current = cancel;
  };

  return { dragging, slot, chipRef, onPointerDown };
}
