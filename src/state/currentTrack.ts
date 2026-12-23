// SPDX-License-Identifier: GPL-3.0-or-later
// The player bar shows the track that plays with what the lists have loaded. A list plays on past
// its loaded pages, and an import can change a track whose list is closed, so such a track is read
// on its own.
import { library } from "../ipc/library";
import { useLibraryStore } from "./library";
import { usePlayerStore } from "./player";

function currentTrack(): string | null {
  return usePlayerStore.getState().state?.current?.trackId ?? null;
}

/** Reads the track that plays from the library. */
export async function readCurrentTrack(): Promise<void> {
  const id = currentTrack();
  if (id === null) return;
  try {
    const { track } = await library.trackFacts(id);
    useLibraryStore.getState().remember([track]);
  } catch {
    // The bar keeps what it knows.
  }
}

/** Reads each track that starts to play and is in no loaded list. */
export function followCurrentTrack(): () => void {
  let last: string | null = null;
  const look = () => {
    const id = currentTrack();
    if (id === last) return;
    last = id;
    if (id !== null && !useLibraryStore.getState().byId.has(id)) void readCurrentTrack();
  };
  look();
  return usePlayerStore.subscribe(look);
}
