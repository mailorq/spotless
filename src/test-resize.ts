// SPDX-License-Identifier: GPL-3.0-or-later
import { act } from "@testing-library/react";

/**
 * jsdom does no layout: this gives the elements a width and tells the observers of those that match
 * `selector` about it. Call it before the first render, and `restore` at the end.
 */
export function observedWidth() {
  const observers = new Set<{ element: Element | null; run: () => void }>();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      entry: { element: Element | null; run: () => void };
      constructor(run: () => void) {
        this.entry = { element: null, run };
        observers.add(this.entry);
      }
      observe(element: Element) {
        this.entry.element = element;
      }
      unobserve() {}
      disconnect() {
        observers.delete(this.entry);
      }
    },
  );
  const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get");
  return {
    resize(selector: string, next: number) {
      width.mockReturnValue(next);
      act(() => observers.forEach(({ element, run }) => element?.matches(selector) && run()));
    },
    restore() {
      width.mockRestore();
      vi.unstubAllGlobals();
    },
  };
}
