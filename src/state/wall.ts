// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { type AlbumRef, useBrowseStore, type View, viewKey } from "./browse";
import { type LeftView, leaveView, returnTo } from "./leftView";

interface WallStore {
  /** The key of the album that was opened from the wall, for as long as it leads back there. */
  opened: string | null;
  /** The album with the tab stop takes the focus once the wall is on the screen. */
  focus: boolean;
}

export const useWallStore = create<WallStore>(() => ({ opened: null, focus: false }));

/** The wall while an album that was opened from it is on the screen. */
let left: LeftView | null = null;

/** Opens an album of the wall, which keeps its place for the way back. */
export function openFromWall(album: AlbumRef) {
  const { view, open } = useBrowseStore.getState();
  const next: View = { kind: "album", album };
  left = leaveView(view);
  useWallStore.setState({ opened: viewKey(next) });
  open(next);
}

/** Shows the wall as it was left, with the focus on the album that was opened. */
export function backToWall() {
  if (left === null) return;
  returnTo(left);
  useWallStore.setState({ focus: true });
}

/** A search made from the album leads back to it; any other view ends the way back. */
useBrowseStore.subscribe(({ view }) => {
  if (view.kind === "search" || viewKey(view) === useWallStore.getState().opened) return;
  left = null;
  useWallStore.setState({ opened: null });
});
