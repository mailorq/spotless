// SPDX-License-Identifier: GPL-3.0-or-later
import type { AlbumItem, ArtistItem, Group, GroupCounts } from "../../ipc/library";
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
  | { kind: "albums"; albumCount: number | null }
  | { kind: "all" }
  | { kind: "heading"; list: ListName }
  | { kind: "playlist"; playlist: PlaylistCard }
  | { kind: "album"; album: AlbumItem }
  | { kind: "artist"; artist: ArtistItem }
  | { kind: "group"; group: Group; trackCount: number }
  | { kind: "pending"; list: ListName; failed: boolean };

/**
 * Adds the rows of one list with its heading and tells whether the next list may follow. `last` is
 * for the tracks that are in none of them, and comes once the list is loaded to its end.
 */
function addList<T extends { id: string }>(
  rows: PanelRow[],
  list: ListName,
  state: PagedList<T>,
  rowOf: (item: T) => PanelRow,
  last: PanelRow | null = null,
): boolean {
  const end = state.complete ? last : null;
  if (state.items.length > 0 || end !== null) {
    rows.push({ kind: "heading", list });
    for (const item of state.items) rows.push(rowOf(item));
    if (end !== null) rows.push(end);
  }
  if ((!state.complete || state.error !== null) && libraryProblem(state.error) === null) {
    rows.push({ kind: "pending", list, failed: state.error !== null });
  }
  return state.complete;
}

/**
 * The wall of covers, unless there are no albums, "All tracks", then the playlists, the albums and
 * the artists, each in the order they were added, with the tracks without an album or an artist
 * after them. A list follows once the one before it is loaded to its end, because its length is not
 * known before.
 */
export function panelRows({ playlists, albums, artists }: PanelLists, counts: GroupCounts | null): PanelRow[] {
  const rows: PanelRow[] = [{ kind: "all" }];
  if (albums.items.length > 0 || !albums.complete) {
    rows.unshift({ kind: "albums", albumCount: albums.complete ? albums.items.length : null });
  }
  const groupRow = (group: Group): PanelRow | null => {
    const trackCount = counts?.[group] ?? 0;
    return trackCount > 0 ? { kind: "group", group, trackCount } : null;
  };
  if (
    addList(rows, "playlists", playlists, (playlist) => ({ kind: "playlist", playlist })) &&
    addList(rows, "albums", albums, (album) => ({ kind: "album", album }), groupRow("noAlbum"))
  ) {
    addList(rows, "artists", artists, (artist) => ({ kind: "artist", artist }), groupRow("noArtist"));
  }
  return rows;
}

export function rowKey(row: PanelRow): string {
  switch (row.kind) {
    case "albums":
    case "all":
      return row.kind;
    case "heading":
      return `heading:${row.list}`;
    case "playlist":
      return `playlist:${row.playlist.id}`;
    case "album":
      return `album:${row.album.id}`;
    case "artist":
      return `artist:${row.artist.id}`;
    case "group":
      return row.group;
    case "pending":
      return `pending:${row.list}`;
  }
}

export function isSelected(row: PanelRow, view: View): boolean {
  switch (row.kind) {
    case "albums":
    case "all":
      return view.kind === row.kind;
    case "playlist":
      return view.kind === "playlist" && view.playlist.id === row.playlist.id;
    case "album":
      return view.kind === "album" && view.album.id === row.album.id;
    case "artist":
      return view.kind === "artist" && view.artist.id === row.artist.id;
    case "group":
      return view.kind === row.group;
    default:
      return false;
  }
}

/**
 * Rows that take the focus. A page on its way is one of them: the offer to load it again turns into
 * it, and the entries that come take its place together with the focus.
 */
export function isOption(row: PanelRow): boolean {
  return row.kind !== "heading";
}
