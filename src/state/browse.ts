// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import {
  type ArtistItem,
  type Fetch,
  type Group,
  type GroupCounts,
  library,
  listenToLibrary,
  type TrackSummary,
} from "../ipc/library";
import type { ListSource } from "../ipc/player";
import { type PlaylistCard, playlists } from "../ipc/playlists";
import { changesSettled, libraryChanged } from "./changes";
import { useAlbums, useArtists, useGroups, useLibraryStore, usePlaylists } from "./library";
import { createPagedList, type LoadedRows } from "./paged";
import { followPlayerTracks, refreshPlayerTracks } from "./playerTracks";

/** An album to show; details are null when it was opened from a track rather than from the list. */
export interface AlbumRef {
  id: string;
  title: string;
  artist: string | null;
  year: number | null;
  trackCount: number | null;
  /** That of the track it was opened from can differ; the first track of the album has the right one. */
  cover: string | null;
}

/** A view that lists tracks. */
export type TrackView =
  | { kind: "all" }
  | { kind: "playlist"; playlist: PlaylistCard }
  | { kind: "album"; album: AlbumRef }
  | { kind: "artist"; artist: ArtistItem }
  | { kind: "search"; query: string; trackCount: number }
  | { kind: Group; trackCount: number };

/** What the middle of the window shows: the wall of the album covers, or tracks. */
export type View = { kind: "albums" } | TrackView;

/** A row of the open view. */
export interface ListedTrack {
  /** The track id, or the entry of a playlist, which can hold one track many times. */
  id: string;
  track: TrackSummary;
  /** The entry of the playlist; null in every other view. */
  item: number | null;
}

export function viewSource(view: TrackView): ListSource {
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
    case "noAlbum":
    case "noArtist":
      return { kind: view.kind };
  }
}

export function viewKey(view: View): string {
  if (view.kind === "albums") return view.kind;
  const source = viewSource(view);
  if (source.kind === "search") return `search:${source.query}`;
  return "id" in source ? `${source.kind}:${source.id}` : source.kind;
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
    case "noAlbum":
    case "noArtist":
      return listed((limit, offset) => library.groupTracks(source.kind, limit, offset));
  }
}

/** Where the user is in a list: how far it is scrolled, in pixels, and the row with the tab stop. */
export interface ListPlace {
  offset: number;
  row: number;
}

export const TOP: ListPlace = { offset: 0, row: 0 };

/** The wall lists albums, so there are no tracks while it is open. */
const NO_TRACKS: LoadedRows<ListedTrack> = { items: [], offset: 0, complete: true };
const noTracks: Fetch<ListedTrack> = () => Promise.resolve([]);

interface BrowseStore {
  view: View;
  /** Where the list of the view starts. */
  start: ListPlace;
  /** Rows of the view that were read before are shown at once, the others are loaded. */
  open: (view: View, rows?: LoadedRows<ListedTrack>, start?: ListPlace) => void;
}

export const useBrowseStore = create<BrowseStore>((set) => ({
  view: { kind: "albums" },
  start: TOP,
  open: (view, rows, start = TOP) => {
    set({ view, start });
    const tracks = useTrackList.getState();
    if (view.kind === "albums") void tracks.open(noTracks, NO_TRACKS);
    else void tracks.open(rowsOf(viewSource(view)), rows);
  },
}));

/** Opens an album from one of its tracks, with the details of the album list when it has them. */
export function albumOf(track: TrackSummary): AlbumRef | null {
  if (track.albumId === null) {
    return null;
  }
  const known = useAlbums.getState().items.find((album) => album.id === track.albumId);
  if (known) return known;
  return { id: track.albumId, title: track.album ?? "", artist: null, year: null, trackCount: null, cover: track.cover };
}

/** The playlist whose tracks are on the screen. */
export function openPlaylist(): PlaylistCard | null {
  const { view } = useBrowseStore.getState();
  return view.kind === "playlist" ? view.playlist : null;
}

/** Shows a changed playlist in its open view, without loading its tracks again. */
export function updateOpenPlaylist(playlist: PlaylistCard) {
  if (openPlaylist()?.id === playlist.id) useBrowseStore.setState({ view: { kind: "playlist", playlist } });
}

function sameCard(a: PlaylistCard, b: PlaylistCard): boolean {
  return a.name === b.name && a.trackCount === b.trackCount && a.cover === b.cover && a.ownCover === b.ownCover;
}

/** The open playlist follows its card in the list, however that changed. */
usePlaylists.subscribe((list, before) => {
  const open = openPlaylist();
  if (open === null || list.items === before.items) return;
  const card = list.items.find(({ id }) => id === open.id);
  if (card && !sameCard(card, open)) updateOpenPlaylist(card);
});

export function isWithoutAlbums(): boolean {
  const { items, complete, error } = useAlbums.getState();
  return complete && error === null && items.length === 0;
}

/** A library without albums has no covers to show, so its tracks take the place of the wall. */
useAlbums.subscribe(() => {
  const { view, open } = useBrowseStore.getState();
  if (view.kind === "albums" && isWithoutAlbums()) open({ kind: "all" });
});

let countings = 0;

/** Counts the tracks of the groups again. Two counts may be answered in either order; the last one asked for holds. */
async function countGroups(): Promise<void> {
  const counting = (countings += 1);
  let counts: GroupCounts;
  try {
    counts = await library.groups();
  } catch {
    // The counts of before are closer to the truth than none.
    return;
  }
  if (counting !== countings) return;
  useGroups.setState({ counts });
  useBrowseStore.setState(({ view }) => {
    const now = withCount(view, counts);
    return now === view ? {} : { view: now };
  });
}

/** The view of a group with the number of tracks it has by now; any other view as it is. */
export function withCount(view: View, counts = useGroups.getState().counts): View {
  if (counts === null || (view.kind !== "noAlbum" && view.kind !== "noArtist")) return view;
  const trackCount = counts[view.kind];
  return view.trackCount === trackCount ? view : { ...view, trackCount };
}

/** Loads every list again after an import, in place, so what is on screen keeps its focus. */
export async function refreshLibrary(): Promise<void> {
  libraryChanged();
  await Promise.all([
    useTrackList.getState().refresh(),
    usePlaylists.getState().refresh(),
    useAlbums.getState().refresh(),
    useArtists.getState().refresh(),
    countGroups(),
    refreshPlayerTracks(),
  ]);
}

/** Loads the first pages and follows library changes; the returned function stops following. */
export async function connectLibrary(): Promise<() => void> {
  useBrowseStore.getState().open(useBrowseStore.getState().view);
  void usePlaylists.getState().open(playlists.list);
  void useAlbums.getState().open(library.albums);
  void useArtists.getState().open(library.artists);
  void countGroups();
  const unfollow = followPlayerTracks();
  const unlisten = await listenToLibrary(() => {
    void refreshLibrary();
  });
  return () => {
    unfollow();
    unlisten();
  };
}
