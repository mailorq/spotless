// SPDX-License-Identifier: GPL-3.0-or-later
import { flushSync } from "react-dom";

const measures = new Map<Element, () => void>();
let observer: ResizeObserver | null = null;

/**
 * Calls `measure` when the size of `element` changes, until the returned function is called. What
 * the measures set is rendered in the same frame: a frame later the elements would be seen with the
 * content of their former size, which shakes while a width is dragged. All of them are read before
 * any of it is rendered, or each would make the browser do its layout again.
 */
export function onResize(element: Element, measure: () => void): (() => void) | undefined {
  if (typeof ResizeObserver !== "function") return undefined;
  observer ??= new ResizeObserver((entries) =>
    flushSync(() => entries.forEach(({ target }) => measures.get(target)?.())),
  );
  measures.set(element, measure);
  observer.observe(element);
  return () => {
    measures.delete(element);
    observer?.unobserve(element);
    if (measures.size > 0) return;
    observer?.disconnect();
    observer = null;
  };
}
