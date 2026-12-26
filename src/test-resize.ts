// SPDX-License-Identifier: GPL-3.0-or-later
import { act } from "@testing-library/react";

type Entries = Array<{ target: Element }>;

/**
 * jsdom does no layout: this gives the elements a width and tells the observers of those that match
 * `selector` about it. Call it before the first render, and `restore` at the end.
 */
export function observedWidth() {
  const observers = new Set<{ targets: Set<Element>; run: (entries: Entries) => void }>();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      targets = new Set<Element>();
      constructor(public run: (entries: Entries) => void) {
        observers.add(this);
      }
      observe(element: Element) {
        this.targets.add(element);
      }
      unobserve(element: Element) {
        this.targets.delete(element);
      }
      disconnect() {
        this.targets.clear();
      }
    },
  );
  const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get");
  return {
    resize(selector: string, next: number) {
      width.mockReturnValue(next);
      act(() =>
        observers.forEach(({ targets, run }) => {
          const entries = [...targets].filter((target) => target.matches(selector)).map((target) => ({ target }));
          if (entries.length > 0) run(entries);
        }),
      );
    },
    restore() {
      width.mockRestore();
      vi.unstubAllGlobals();
    },
  };
}
