// SPDX-License-Identifier: GPL-3.0-or-later
import { flushSync } from "react-dom";

/**
 * Calls `measure` when the size of `element` changes, until the returned function is called. What
 * it sets is rendered in the same frame: a frame later the element would be seen with the content
 * of its former size, which shakes while its width is dragged.
 */
export function onResize(element: Element, measure: () => void): (() => void) | undefined {
  if (typeof ResizeObserver !== "function") return undefined;
  const observer = new ResizeObserver(() => flushSync(measure));
  observer.observe(element);
  return () => observer.disconnect();
}
