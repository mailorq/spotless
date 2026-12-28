// SPDX-License-Identifier: GPL-3.0-or-later
import {
  isWithoutAlbums,
  type ListedTrack,
  type ListPlace,
  TOP,
  useBrowseStore,
  useTrackList,
  type View,
  viewKey,
  withCount,
} from "./browse";
import { libraryVersion } from "./changes";
import { isDeleted, usePlaylists } from "./library";
import type { LoadedRows } from "./paged";

/** A view as the user left it, to come back to. */
export interface LeftView {
  view: View;
  rows: LoadedRows<ListedTrack>;
  place: ListPlace;
  /** Of the library the rows were read from; null when some of them may be older. */
  version: number | null;
}

/**
 * The place in the open list. It changes with every scroll and nothing renders for it. The key
 * tells it from that of a list which is still on the screen while another view opens.
 */
let current = { key: "", place: TOP };

export function keepPlace(view: View, place: ListPlace) {
  current = { key: viewKey(view), place };
}

/** Takes the rows of `view` from the track list, before another view replaces them there. */
export function leaveView(view: View): LeftView {
  const { items, offset, complete, loading, error } = useTrackList.getState();
  return {
    view,
    rows: { items, offset, complete },
    place: current.key === viewKey(view) ? current.place : TOP,
    version: loading || error !== null ? null : libraryVersion(),
  };
}

/**
 * A playlist can be changed or deleted, and a group can grow, while it is not open. That there are
 * no albums can become known then too.
 */
function asItIsNow(view: View): View {
  if (view.kind === "albums" && isWithoutAlbums()) return { kind: "all" };
  if (view.kind !== "playlist") return withCount(view);
  if (isDeleted(view.playlist.id)) return { kind: "all" };
  const playlist = usePlaylists.getState().items.find(({ id }) => id === view.playlist.id);
  return playlist ? { kind: "playlist", playlist } : view;
}

/** Shows the view at once as it was left; what changed since then follows in place. */
export function returnTo(left: LeftView) {
  const { open } = useBrowseStore.getState();
  const view = asItIsNow(left.view);
  if (viewKey(view) !== viewKey(left.view)) {
    open(view);
    return;
  }
  open(view, left.rows, left.place);
  if (left.version !== libraryVersion()) void useTrackList.getState().refresh();
}
