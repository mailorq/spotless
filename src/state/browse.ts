// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { type ArtistItem, library, listenToLibrary, type TrackSummary } from "../ipc/library";
import { useAlbums, useArtists, useLibraryStore } from "./library";
import { createPagedList } from "./paged";

/** An album to show; details are null when it was opened from a track rather than from the list. */
export interface AlbumRef {
  id: string;
  title: string;
  artist: string | null;
  year: number | null;
  trackCount: number | null;
}

export type View = { kind: "all" } | { kind: "album"; album: AlbumRef } | { kind: "artist"; artist: ArtistItem };

export function viewKey(view: View): string {
  switch (view.kind) {
    case "all":
      return "all";
    case "album":
      return `album:${view.album.id}`;
    case "artist":
      return `artist:${view.artist.id}`;
  }
}

/** The tracks of the open view. */
export const useTrackList = createPagedList<TrackSummary>((page) => useLibraryStore.getState().remember(page));

function sourceOf(view: View) {
  switch (view.kind) {
    case "all":
      return library.tracks;
    case "album": {
      const { id } = view.album;
      return (limit: number, offset: number) => library.albumTracks(id, limit, offset);
    }
    case "artist": {
      const { id } = view.artist;
      return (limit: number, offset: number) => library.artistTracks(id, limit, offset);
    }
  }
}

interface BrowseStore {
  view: View;
  open: (view: View) => void;
}

export const useBrowseStore = create<BrowseStore>((set) => ({
  view: { kind: "all" },
  open: (view) => {
    set({ view });
    void useTrackList.getState().open(sourceOf(view));
  },
}));

/** Opens an album from one of its tracks, with the details of the album list when it has them. */
export function albumOf(track: TrackSummary): AlbumRef | null {
  if (track.albumId === null) {
    return null;
  }
  const known = useAlbums.getState().items.find((album) => album.id === track.albumId);
  return known ?? { id: track.albumId, title: track.album ?? "", artist: null, year: null, trackCount: null };
}

/** Loads every list again after an import. */
export async function refreshLibrary(): Promise<void> {
  const { view } = useBrowseStore.getState();
  // The tracks of an album are ordered by disc and number, so new ones can land anywhere.
  const tracks =
    view.kind === "album" ? useTrackList.getState().open(sourceOf(view)) : useTrackList.getState().refresh();
  await Promise.all([tracks, useAlbums.getState().refresh(), useArtists.getState().refresh()]);
}

/** Loads the first pages and follows library changes; the returned function stops following. */
export async function connectLibrary(): Promise<() => void> {
  useBrowseStore.getState().open(useBrowseStore.getState().view);
  void useAlbums.getState().open(library.albums);
  void useArtists.getState().open(library.artists);
  return listenToLibrary(() => {
    void refreshLibrary();
  });
}
