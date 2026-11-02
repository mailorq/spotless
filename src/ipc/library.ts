// SPDX-License-Identifier: GPL-3.0-or-later
// Library commands and events. Shapes match src-tauri/src/ipc.rs.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listenAll } from "./events";
import { call } from "./invoke";

/** Upper bound of `limit` in every list command. */
export const MAX_PAGE = 500;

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
}

export interface AlbumItem {
  id: string;
  title: string;
  artist: string | null;
  year: number | null;
  trackCount: number;
}

export interface ArtistItem {
  id: string;
  name: string;
  trackCount: number;
}

export type Fetch<T> = (limit: number, offset: number) => Promise<T[]>;

export const library = {
  /** All tracks in the order they were added. */
  tracks: (limit: number, offset: number) => call<TrackSummary[]>("library_tracks", { limit, offset }),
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
};

/** `library://changed` follows every import; it carries no payload. */
export function listenToLibrary(onChanged: () => void): Promise<UnlistenFn> {
  return listenAll({ "library://changed": () => onChanged() });
}
