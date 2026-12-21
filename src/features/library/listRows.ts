// SPDX-License-Identifier: GPL-3.0-or-later
import type { TrackSummary } from "../../ipc/library";
import type { View } from "../../state/browse";

export type ListRow =
  | { kind: "track"; track: TrackSummary; position: number }
  | { kind: "disc"; disc: number }
  | { kind: "pending"; slot: number };

/** The number of tracks the open album or artist has, when the list does not know it yet. */
export function expectedTracks(view: View): number | null {
  if (view.kind === "album") return view.album.trackCount;
  if (view.kind === "artist") return view.artist.trackCount;
  return null;
}

/**
 * Tracks with a disc heading before each disc of an album that has several, then one
 * placeholder per track not loaded yet (or a single one when the total is unknown).
 */
export function listRows(view: View, tracks: TrackSummary[], complete: boolean): ListRow[] {
  const discOf = (track: TrackSummary) => track.discNumber ?? 1;
  const first = tracks[0];
  const discs = view.kind === "album" && first !== undefined && tracks.some((track) => discOf(track) !== discOf(first));
  const rows: ListRow[] = [];
  let disc: number | null = null;
  tracks.forEach((track, position) => {
    if (discs && discOf(track) !== disc) {
      disc = discOf(track);
      rows.push({ kind: "disc", disc });
    }
    rows.push({ kind: "track", track, position });
  });
  if (!complete) {
    const total = expectedTracks(view);
    const missing = total !== null && total > tracks.length ? total - tracks.length : 1;
    for (let slot = 0; slot < missing; slot += 1) rows.push({ kind: "pending", slot });
  }
  return rows;
}

export function rowKey(row: ListRow): string {
  switch (row.kind) {
    case "track":
      return row.track.id;
    case "disc":
      return `disc:${row.disc}`;
    case "pending":
      return `pending:${row.slot}`;
  }
}
