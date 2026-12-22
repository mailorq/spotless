// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { type ArtistItem, type Fetch, library, listenToLibrary, type TrackSummary } from "../ipc/library";
import type { ListSource } from "../ipc/player";
import { type PlaylistCard, playlists } from "../ipc/playlists";
import { changesSettled, libraryChanged } from "./changes";
import { useAlbums, useArtists, useLibraryStore, usePlaylists } from "./library";
import { createPagedList, type LoadedRows } from "./paged";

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
  | { kind: "artist"; artist: ArtistItem }
  | { kind: "search"; query: string; trackCount: number };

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
    case "search":
      return { kind: "search", query: view.query };
  }
}

export function viewKey(view: View): string {
  const source = viewSource(view);
  if (source.kind === "all") return "all";
  return `${source.kind}:${source.kind === "search" ? source.query : source.id}`;
}

/** The tracks of the open view. */
export const useTrackList = createPagedList<ListedTrack>(
  (page) => useLibraryStore.getState().remember(page.map((row) => row.track)),
  changesSettled,
);

function listed(tracks: Fetch<TrackSummary>): Fetch<ListedTrack> {
  return async (limit, offset) => (await tracks(limit, offset)).map((track) => ({ id: track.id, track, item: null }));
}

export function rowsOf(source: ListSource): Fetch<ListedTrack> {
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
    case "search":
      return listed((limit, offset) => library.searchTracks(source.query, limit, offset));
  }
}

/** Where the user is in a list: how far it is scrolled, in pixels, and the row with the tab stop. */
export interface ListPlace {
  offset: number;
  row: number;
}

export const TOP: ListPlace = { offset: 0, row: 0 };

interface BrowseStore {
  view: View;
  /** Where the list of the view starts. */
  start: ListPlace;
  /** Rows of the view that were read before are shown at once, the others are loaded. */
  open: (view: View, rows?: LoadedRows<ListedTrack>, start?: ListPlace) => void;
}

export const useBrowseStore = create<BrowseStore>((set) => ({
  view: { kind: "all" },
  start: TOP,
  open: (view, rows, start = TOP) => {
    set({ view, start });
    void useTrackList.getState().open(rowsOf(viewSource(view)), rows);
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

/** The open playlist shows the name and the count the list has, however they changed there. */
usePlaylists.subscribe((list, before) => {
  const open = openPlaylist();
  if (open === null || list.items === before.items) return;
  const card = list.items.find(({ id }) => id === open.id);
  if (card && (card.name !== open.name || card.trackCount !== open.trackCount)) updateOpenPlaylist(card);
});

/** Loads every list again after an import, in place, so what is on screen keeps its focus. */
export async function refreshLibrary(): Promise<void> {
  libraryChanged();
  await Promise.all([
    useTrackList.getState().refresh(),
    usePlaylists.getState().refresh(),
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
