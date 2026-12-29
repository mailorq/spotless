// SPDX-License-Identifier: GPL-3.0-or-later
// Library commands and events. Shapes match crates/app/src/view.rs.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listenAll } from "./events";
import { call } from "./invoke";
import type { PlaylistCard } from "./playlists";

/** Upper bound of `limit` in every list command and of the ids in `tracksById`. */
export const MAX_PAGE = 500;

/** The longest text to search for, in characters (`MAX_QUERY_CHARS` in crates/core). */
export const MAX_QUERY = 200;

export interface TrackSummary {
  id: string;
  title: string;
  artists: string[];
  album: string | null;
  albumId: string | null;
  trackNumber: number | null;
  discNumber: number | null;
  durationMs: number | null;
  container: string;
  codec: string;
  bitrateKbps: number | null;
  sampleRateHz: number | null;
  lossless: boolean;
  /** The picture of the file, otherwise the cover of its album. */
  cover: string | null;
}

/** What the details of a track show besides its row. */
export interface TrackFacts {
  track: TrackSummary;
  albumArtist: string | null;
  year: number | null;
  channels: number | null;
  sizeBytes: number;
  addedAtMs: number;
}

export interface AlbumItem {
  id: string;
  title: string;
  artist: string | null;
  year: number | null;
  trackCount: number;
  /** That of its first track with a picture. */
  cover: string | null;
}

export interface ArtistItem {
  id: string;
  name: string;
  trackCount: number;
}

/** The tracks that no album and no artist lists. */
export type Group = "noAlbum" | "noArtist";

/** How many tracks each group has. */
export type GroupCounts = Record<Group, number>;

export interface Found<T> {
  /** The best matches, at most as many as were asked for. */
  items: T[];
  /** How many there are. */
  total: number;
}

export interface SearchResults {
  /** How many tracks `searchTracks` has to give. */
  trackCount: number;
  albums: Found<AlbumItem>;
  artists: Found<ArtistItem>;
  playlists: Found<PlaylistCard>;
}

export type Fetch<T> = (limit: number, offset: number) => Promise<T[]>;

export const library = {
  /** All tracks in the order they were added. */
  tracks: (limit: number, offset: number) => call<TrackSummary[]>("library_tracks", { limit, offset }),
  /** Tracks of any list in the order asked for; those that are gone are left out. */
  tracksById: (trackIds: string[]) => call<TrackSummary[]>("library_tracks_by_id", { trackIds }),
  /** Albums in the order their first track was added. */
  albums: (limit: number, offset: number) => call<AlbumItem[]>("library_albums", { limit, offset }),
  /** Artists in the order their first track was added. */
  artists: (limit: number, offset: number) => call<ArtistItem[]>("library_artists", { limit, offset }),
  /** The tracks of an album in disc and track order. */
  albumTracks: (album: string, limit: number, offset: number) =>
    call<TrackSummary[]>("library_album_tracks", { album, limit, offset }),
  /** The tracks an artist is credited on, in the order they were added. */
  artistTracks: (artist: string, limit: number, offset: number) =>
    call<TrackSummary[]>("library_artist_tracks", { artist, limit, offset }),
  groups: () => call<GroupCounts>("library_groups"),
  /** The tracks of a group in the order they were added. */
  groupTracks: (group: Group, limit: number, offset: number) =>
    call<TrackSummary[]>("library_group_tracks", { group, limit, offset }),
  /** Fails with `listChanged` when the track is gone. */
  trackFacts: (track: string) => call<TrackFacts>("library_track_details", { track }),
  /**
   * The best `limit` albums, artists and playlists for what the user typed. Two searches may be
   * answered in either order.
   */
  search: (query: string, limit: number) => call<SearchResults>("library_search", { query, limit }),
  /** The tracks found, better titles first. */
  searchTracks: (query: string, limit: number, offset: number) =>
    call<TrackSummary[]>("library_search_tracks", { query, limit, offset }),
};

/** `library://changed` follows every import; it carries no payload. */
export function listenToLibrary(onChanged: () => void): Promise<UnlistenFn> {
  return listenAll({ "library://changed": () => onChanged() });
}
