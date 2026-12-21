// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { type ArtistItem, type Fetch, library, listenToLibrary, type TrackSummary } from "../ipc/library";
import type { ListSource } from "../ipc/player";
import { type PlaylistCard, playlists } from "../ipc/playlists";
import { changesSettled } from "./changes";
import { useAlbums, useArtists, useLibraryStore, usePlaylists } from "./library";
import { createPagedList } from "./paged";

/** An album to show; details are null when it was opened from a track rather than from the list. */
export interface AlbumRef {
  id: string;
  title: string;
  artist: string | null;
  year: number | null;
  trackCount: number | null;
}

export type View =
  | { kind: "all" }
  | { kind: "playlist"; playlist: PlaylistCard }
  | { kind: "album"; album: AlbumRef }
  | { kind: "artist"; artist: ArtistItem };

/** A row of the open view. */
export interface ListedTrack {
  /** The track id, or the entry of a playlist, which can hold one track many times. */
  id: string;
  track: TrackSummary;
  /** The entry of the playlist; null in every other view. */
  item: number | null;
}

export function viewSource(view: View): ListSource {
  switch (view.kind) {
    case "all":
      return { kind: "all" };
    case "playlist":
      return { kind: "playlist", id: view.playlist.id };
    case "album":
      return { kind: "album", id: view.album.id };
    case "artist":
      return { kind: "artist", id: view.artist.id };
  }
}

export function viewKey(view: View): string {
  const source = viewSource(view);
  return source.kind === "all" ? "all" : `${source.kind}:${source.id}`;
}

/** The tracks of the open view. */
export const useTrackList = createPagedList<ListedTrack>(
  (page) => useLibraryStore.getState().remember(page.map((row) => row.track)),
  changesSettled,
);

function listed(tracks: Fetch<TrackSummary>): Fetch<ListedTrack> {
  return async (limit, offset) => (await tracks(limit, offset)).map((track) => ({ id: track.id, track, item: null }));
}

function rowsOf(source: ListSource): Fetch<ListedTrack> {
  switch (source.kind) {
    case "all":
      return listed(library.tracks);
    case "playlist":
      return async (limit, offset) =>
        (await playlists.tracks(source.id, limit, offset)).map(({ item, track }) => ({ id: String(item), track, item }));
    case "album":
      return listed((limit, offset) => library.albumTracks(source.id, limit, offset));
    case "artist":
      return listed((limit, offset) => library.artistTracks(source.id, limit, offset));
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
    void useTrackList.getState().open(rowsOf(viewSource(view)));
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

/** The playlist whose tracks are on the screen. */
export function openPlaylist(): PlaylistCard | null {
  const { view } = useBrowseStore.getState();
  return view.kind === "playlist" ? view.playlist : null;
}

/** Shows the new name or count of a playlist in its open view, without loading its tracks again. */
export function updateOpenPlaylist(playlist: PlaylistCard) {
  if (openPlaylist()?.id === playlist.id) useBrowseStore.setState({ view: { kind: "playlist", playlist } });
}

/** Loads the playlists again and brings the open one up to date with them. */
export async function refreshPlaylists(): Promise<void> {
  await usePlaylists.getState().refresh();
  const open = openPlaylist();
  const stored = usePlaylists.getState().items.find((playlist) => playlist.id === open?.id);
  if (open && stored && (stored.name !== open.name || stored.trackCount !== open.trackCount)) {
    updateOpenPlaylist(stored);
  }
}

/** Loads every list again after an import, in place, so what is on screen keeps its focus. */
export async function refreshLibrary(): Promise<void> {
  await Promise.all([
    useTrackList.getState().refresh(),
    refreshPlaylists(),
    useAlbums.getState().refresh(),
    useArtists.getState().refresh(),
  ]);
}

/** Loads the first pages and follows library changes; the returned function stops following. */
export async function connectLibrary(): Promise<() => void> {
  useBrowseStore.getState().open(useBrowseStore.getState().view);
  void usePlaylists.getState().open(playlists.list);
  void useAlbums.getState().open(library.albums);
  void useArtists.getState().open(library.artists);
  return listenToLibrary(() => {
    void refreshLibrary();
  });
}
