// SPDX-License-Identifier: GPL-3.0-or-later
import { act, renderHook } from "@testing-library/react";
import { useLayout } from "./layout";

/** A window of `width` em whose media queries can be changed later. */
function windowOf(width: number) {
  const listeners = new Set<() => void>();
  const state = { width };
  window.matchMedia = vi.fn((query: string) => ({
    get matches() {
      return state.width >= Number(/min-width: ([\d.]+)em/.exec(query)?.[1]);
    },
    media: query,
    addEventListener: (_: string, listener: () => void) => listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) => listeners.delete(listener),
  })) as unknown as typeof window.matchMedia;
  return {
    resize(next: number) {
      state.width = next;
      listeners.forEach((listener) => listener());
    },
    listeners,
  };
}

describe("useLayout", () => {
  afterEach(() => {
    Reflect.deleteProperty(window, "matchMedia");
  });

  it("follows the width of the window", () => {
    const view = windowOf(80);
    const { result, unmount } = renderHook(() => useLayout());
    expect(result.current).toBe("wide");
    act(() => view.resize(60));
    expect(result.current).toBe("medium");
    act(() => view.resize(40));
    expect(result.current).toBe("narrow");
    unmount();
    expect(view.listeners.size).toBe(0);
  });

  it("assumes a wide window where media queries are missing", () => {
    Reflect.deleteProperty(window, "matchMedia");
    const { result } = renderHook(() => useLayout());
    expect(result.current).toBe("wide");
  });
});
