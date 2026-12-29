// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { listenToPlayer, player, type PlayerState, type Position, type Queue } from "../ipc/player";
import { rememberChoices, restoreChoices, storedChoices } from "./playerChoices";

export interface PlayerStore {
  state: PlayerState | null;
  queue: Queue | null;
}

/** Player status and queue; changes a few times per track. */
export const usePlayerStore = create<PlayerStore>(() => ({ state: null, queue: null }));

/** Playback position; changes about five times per second, so only what moves with the music reads it. */
export const usePositionStore = create<Position>(() => ({ positionMs: 0, durationMs: null }));

/**
 * Subscribes to player events, then fills in whatever the engine reported before the window
 * listened. Events that arrive first win over the older snapshot.
 */
export async function connectPlayer(): Promise<() => void> {
  let received = { state: false, queue: false, position: false };
  // The engine starts with its defaults, which must not replace the choices of the last start.
  const stored = storedChoices();
  let restored = false;
  const unlisten = await listenToPlayer({
    onState: (state) => {
      received = { ...received, state: true };
      usePlayerStore.setState({ state });
      if (restored) rememberChoices(state);
    },
    onQueue: (queue) => {
      received = { ...received, queue: true };
      usePlayerStore.setState({ queue });
    },
    onPosition: (position) => {
      received = { ...received, position: true };
      usePositionStore.setState(position);
    },
  });
  try {
    const snapshot = await player.snapshot();
    if (!received.state && snapshot.state) {
      usePlayerStore.setState({ state: snapshot.state });
    }
    if (!received.queue && snapshot.queue) {
      usePlayerStore.setState({ queue: snapshot.queue });
    }
    if (!received.position && snapshot.position) {
      usePositionStore.setState(snapshot.position);
    }
  } catch {
    // The events still arrive; the interface shows the player as unavailable until then.
  }
  const { state } = usePlayerStore.getState();
  if (stored !== null && state !== null) await restoreChoices(stored, state);
  restored = true;
  return unlisten;
}
