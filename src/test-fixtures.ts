// SPDX-License-Identifier: GPL-3.0-or-later
// Values shared by the tests.
import { act } from "@testing-library/react";
import type { AlbumItem, ArtistItem, TrackSummary } from "./ipc/library";
import type { PlaylistCard, PlaylistEntry } from "./ipc/playlists";
import type { ListedTrack } from "./state/browse";

export function track(id: string, overrides: Partial<TrackSummary> = {}): TrackSummary {
  return {
    id,
    title: `Track ${id}`,
    artists: ["Artist"],
    album: null,
    albumId: null,
    trackNumber: null,
    discNumber: null,
    durationMs: 185_000,
    container: "flac",
    codec: "flac",
    bitrateKbps: null,
    sampleRateHz: 44_100,
    lossless: true,
    cover: null,
    ...overrides,
  };
}

/** `count` tracks with ids `t0`, `t1`, and so on from `from`. */
export function tracks(count: number, from = 0): TrackSummary[] {
  return Array.from({ length: count }, (_, index) => track(`t${from + index}`));
}

export function playlist(id: string, overrides: Partial<PlaylistCard> = {}): PlaylistCard {
  return { id, name: `Playlist ${id}`, trackCount: 3, cover: null, ownCover: false, ...overrides };
}

/** Playlist entries numbered from 1 in the order of the tracks, as the playlist command answers. */
export function entries(items: readonly TrackSummary[]): PlaylistEntry[] {
  return items.map((track, index) => ({ item: index + 1, track }));
}

/** Tracks as the rows of a view other than a playlist. */
export function listed(items: readonly TrackSummary[]): ListedTrack[] {
  return items.map((track) => ({ id: track.id, track, item: null }));
}

export function album(id: string, overrides: Partial<AlbumItem> = {}): AlbumItem {
  return { id, title: `Album ${id}`, artist: "Artist", year: 2001, trackCount: 10, cover: null, ...overrides };
}

export function artist(id: string, overrides: Partial<ArtistItem> = {}): ArtistItem {
  return { id, name: `Artist ${id}`, trackCount: 3, ...overrides };
}

/** A page source over a fixed list, as the list commands answer. */
export function pagesOf<T>(items: readonly T[]) {
  return vi.fn(async (limit: number, offset: number) => items.slice(offset, offset + limit));
}

/** A promise that is answered by hand, for answers that come late or in another order. */
export function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

/**
 * Lets pages, events and the scroll work of the list virtualizer finish inside `act`, so their
 * updates land before the test ends rather than in the next one.
 */
export function settle(): Promise<void> {
  return act(() => new Promise<void>((resolve) => setTimeout(resolve, 50)));
}
