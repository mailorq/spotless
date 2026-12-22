// SPDX-License-Identifier: GPL-3.0-or-later
import type { AlbumItem, ArtistItem } from "../../ipc/library";
import type { PlaylistCard } from "../../ipc/playlists";
import type { View } from "../../state/browse";
import { libraryProblem } from "../../state/library";
import type { PagedList } from "../../state/paged";

export interface PanelLists {
  playlists: PagedList<PlaylistCard>;
  albums: PagedList<AlbumItem>;
  artists: PagedList<ArtistItem>;
}

export type ListName = keyof PanelLists;

export type PanelRow =
  | { kind: "all" }
  | { kind: "heading"; list: ListName }
  | { kind: "playlist"; playlist: PlaylistCard }
  | { kind: "album"; album: AlbumItem }
  | { kind: "artist"; artist: ArtistItem }
  | { kind: "pending"; list: ListName; failed: boolean };

/** Adds the rows of one list with its heading and tells whether the next list may follow. */
function addList<T extends { id: string }>(
  rows: PanelRow[],
  list: ListName,
  state: PagedList<T>,
  rowOf: (item: T) => PanelRow,
): boolean {
  if (state.items.length > 0) {
    rows.push({ kind: "heading", list });
    for (const item of state.items) rows.push(rowOf(item));
  }
  if ((!state.complete || state.error !== null) && libraryProblem(state.error) === null) {
    rows.push({ kind: "pending", list, failed: state.error !== null });
  }
  return state.complete;
}

/**
 * "All tracks", then the playlists, the albums and the artists, each in the order they were
 * added. A list follows once the one before it is loaded to its end, because its length is not
 * known before.
 */
export function panelRows({ playlists, albums, artists }: PanelLists): PanelRow[] {
  const rows: PanelRow[] = [{ kind: "all" }];
  if (
    addList(rows, "playlists", playlists, (playlist) => ({ kind: "playlist", playlist })) &&
    addList(rows, "albums", albums, (album) => ({ kind: "album", album }))
  ) {
    addList(rows, "artists", artists, (artist) => ({ kind: "artist", artist }));
  }
  return rows;
}

export function rowKey(row: PanelRow): string {
  switch (row.kind) {
    case "all":
      return "all";
    case "heading":
      return `heading:${row.list}`;
    case "playlist":
      return `playlist:${row.playlist.id}`;
    case "album":
      return `album:${row.album.id}`;
    case "artist":
      return `artist:${row.artist.id}`;
    case "pending":
      return `pending:${row.list}`;
  }
}

export function isSelected(row: PanelRow, view: View): boolean {
  switch (row.kind) {
    case "all":
      return view.kind === "all";
    case "playlist":
      return view.kind === "playlist" && view.playlist.id === row.playlist.id;
    case "album":
      return view.kind === "album" && view.album.id === row.album.id;
    case "artist":
      return view.kind === "artist" && view.artist.id === row.artist.id;
    default:
      return false;
  }
}

/** Rows that take the focus and can be chosen: everything but headings and a page on its way. */
export function isOption(row: PanelRow): boolean {
  return row.kind !== "heading" && !(row.kind === "pending" && !row.failed);
}
