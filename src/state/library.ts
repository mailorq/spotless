// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { library, type TrackSummary } from "../ipc/player";

/** Number of tracks loaded at start; the list is not paged yet. */
export const FIRST_PAGE = 500;

export type LibraryStatus = "loading" | "ready" | "unavailable";
/** Why the library is unavailable: held by another window, written by a newer version, or any other failure. */
export type LibraryProblem = "locked" | "tooNew" | "other";

function problemOf(reason: unknown): LibraryProblem {
  if (reason === "libraryLocked") return "locked";
  if (reason === "libraryTooNew") return "tooNew";
  return "other";
}

interface LibraryStore {
  status: LibraryStatus;
  problem: LibraryProblem | null;
  tracks: TrackSummary[];
  byId: ReadonlyMap<string, TrackSummary>;
  load: () => Promise<void>;
}

export const useLibraryStore = create<LibraryStore>((set) => ({
  status: "loading",
  problem: null,
  tracks: [],
  byId: new Map(),
  load: async () => {
    set({ status: "loading", problem: null });
    try {
      const tracks = await library.tracks(FIRST_PAGE, 0);
      set({ status: "ready", tracks, byId: new Map(tracks.map((track) => [track.id, track])) });
    } catch (reason) {
      set({ status: "unavailable", problem: problemOf(reason), tracks: [], byId: new Map() });
    }
  },
}));
