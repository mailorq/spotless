// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { appWindow, listenToSize, windowFrame } from "../ipc/window";

export const useWindowStore = create<{ maximized: boolean }>(() => ({ maximized: false }));

/** Follows whether the window is maximized where the page draws its buttons. */
export async function connectWindow(): Promise<() => void> {
  if (windowFrame() !== "none") return () => {};
  let asking = false;
  let changed = false;
  // A drag of an edge changes the size at every step; one question at a time is enough.
  const ask = async () => {
    changed = true;
    if (asking) return;
    asking = true;
    try {
      while (changed) {
        changed = false;
        useWindowStore.setState({ maximized: await appWindow.isMaximized() });
      }
    } finally {
      asking = false;
    }
  };
  const stop = await listenToSize(() => void ask());
  void ask();
  return stop;
}
