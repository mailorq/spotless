// SPDX-License-Identifier: GPL-3.0-or-later
// Playlist commands. Shapes match crates/app/src/view/playlists.rs. The commands run on a thread
// pool, so two changes sent without waiting for the first may finish in either order.
import { call } from "./invoke";
import type { TrackSummary } from "./library";

/** The longest name, in characters. */
export const MAX_PLAYLIST_NAME = 200;

/** The most tracks one playlist holds (`MAX_PLAYLIST_ITEMS` in crates/storage). */
export const MAX_PLAYLIST_TRACKS = 100_000;

export interface PlaylistCard {
  id: string;
  name: string;
  trackCount: number;
  /** The one the user chose, otherwise that of its first track. */
  cover: string | null;
  /** The user chose the cover, so it can be taken away. */
  ownCover: boolean;
}

export interface PlaylistEntry {
  /** The id of the entry: a track can be in a playlist many times, each time with its own. */
  item: number;
  track: TrackSummary;
}

/** What to do with tracks the playlist already has: ask first, leave them out, or add them again. */
export type OnDuplicates = "ask" | "skip" | "add";

export interface AddOutcome {
  added: number;
  /** How many of the given tracks were there already; with `ask` nothing was added then. */
  duplicates: number;
}

export const playlists = {
  /** Playlists in the order they were created. */
  list: (limit: number, offset: number) => call<PlaylistCard[]>("playlist_list", { limit, offset }),
  tracks: (playlist: string, limit: number, offset: number) =>
    call<PlaylistEntry[]>("playlist_tracks", { playlist, limit, offset }),
  /** Makes a playlist that holds `trackIds`, or nothing at all. */
  create: (name: string, trackIds: string[]) => call<PlaylistCard>("playlist_create", { name, trackIds }),
  /** Answers with the name as it is stored. */
  rename: (playlist: string, name: string) => call<PlaylistCard>("playlist_rename", { playlist, name }),
  delete: (playlist: string) => call<null>("playlist_delete", { playlist }),
  add: (playlist: string, trackIds: string[], duplicates: OnDuplicates) =>
    call<AddOutcome>("playlist_add", { playlist, trackIds, duplicates }),
  remove: (playlist: string, items: number[]) => call<null>("playlist_remove", { playlist, items }),
  /** Puts the entries, in their order, right before the entry `before`; null means the end. */
  move: (playlist: string, items: number[], before: number | null) =>
    call<null>("playlist_move", { playlist, items, before }),
  /** Opens the system file dialog and makes the cover from the picture; null when the user closed it. */
  chooseCover: (playlist: string) => call<PlaylistCard | null>("playlist_choose_cover", { playlist }),
  removeCover: (playlist: string) => call<PlaylistCard>("playlist_remove_cover", { playlist }),
};
