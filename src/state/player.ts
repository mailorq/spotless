// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { listenToPlayer, player, type PlayerState, type Position, type Queue } from "../ipc/player";

export interface PlayerStore {
  state: PlayerState | null;
  queue: Queue | null;
}

/** Player status and queue; changes a few times per track. */
export const usePlayerStore = create<PlayerStore>(() => ({ state: null, queue: null }));

/** Playback position; changes up to ten times per second, so only the progress display reads it. */
export const usePositionStore = create<Position>(() => ({ positionMs: 0, durationMs: null }));

/**
 * Subscribes to player events, then fills in whatever the engine reported before the window
 * listened. Events that arrive first win over the older snapshot.
 */
export async function connectPlayer(): Promise<() => void> {
  let received = { state: false, queue: false, position: false };
  const unlisten = await listenToPlayer({
    onState: (state) => {
      received = { ...received, state: true };
      usePlayerStore.setState({ state });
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
  return unlisten;
}
