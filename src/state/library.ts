// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import type { CommandError } from "../ipc/invoke";
import type { AlbumItem, ArtistItem, GroupCounts, TrackSummary } from "../ipc/library";
import type { PlaylistCard } from "../ipc/playlists";
import { changesSettled } from "./changes";
import { createPagedList } from "./paged";

/** Why the library is unavailable: held by another window, written by a newer version, or any other failure. */
export type LibraryProblem = "locked" | "tooNew" | "other";

/** Errors that mean the library itself could not be opened, as opposed to one list failing. */
export function libraryProblem(error: CommandError | null): LibraryProblem | null {
  switch (error) {
    case "libraryLocked":
      return "locked";
    case "libraryTooNew":
      return "tooNew";
    case "libraryUnavailable":
      return "other";
    default:
      return null;
  }
}

interface LibraryStore {
  /**
   * Every track any list has loaded, so the queue and the player bar can name tracks from
   * lists that are no longer shown. One map that grows, as a copy for each page of a large
   * library would drop frames; `revision` tells that it changed.
   */
  byId: ReadonlyMap<string, TrackSummary>;
  revision: number;
  remember: (tracks: readonly TrackSummary[]) => void;
}

export const useLibraryStore = create<LibraryStore>((set, get) => ({
  byId: new Map(),
  revision: 0,
  remember: (tracks) => {
    if (tracks.length === 0) {
      return;
    }
    const byId = get().byId as Map<string, TrackSummary>;
    for (const track of tracks) {
      byId.set(track.id, track);
    }
    set(({ revision }) => ({ revision: revision + 1 }));
  },
}));

export const usePlaylists = createPagedList<PlaylistCard>(undefined, changesSettled);
export const useAlbums = createPagedList<AlbumItem>();
export const useArtists = createPagedList<ArtistItem>();

/** Whether the playlist was deleted: a list that is loaded to its end does not have it. */
export function isDeleted(playlist: string): boolean {
  const { items, complete } = usePlaylists.getState();
  return complete && !items.some(({ id }) => id === playlist);
}

/** The counts are null until they are read. */
export const useGroups = create<{ counts: GroupCounts | null }>(() => ({ counts: null }));
