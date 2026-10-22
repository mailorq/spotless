// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { library, type TrackSummary } from "../ipc/player";

/** Number of tracks loaded at start; the list is not paged yet. */
export const FIRST_PAGE = 500;

export type LibraryStatus = "loading" | "ready" | "unavailable";

interface LibraryStore {
  status: LibraryStatus;
  tracks: TrackSummary[];
  byId: ReadonlyMap<string, TrackSummary>;
  load: () => Promise<void>;
}

export const useLibraryStore = create<LibraryStore>((set) => ({
  status: "loading",
  tracks: [],
  byId: new Map(),
  load: async () => {
    set({ status: "loading" });
    try {
      const tracks = await library.tracks(FIRST_PAGE, 0);
      set({ status: "ready", tracks, byId: new Map(tracks.map((track) => [track.id, track])) });
    } catch {
      set({ status: "unavailable", tracks: [], byId: new Map() });
    }
  },
}));
