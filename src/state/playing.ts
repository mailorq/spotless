// SPDX-License-Identifier: GPL-3.0-or-later
import { commandError } from "../ipc/invoke";
import { type ListStart, player } from "../ipc/player";
import { type View, viewSource } from "./browse";
import { changesSettled } from "./changes";
import { useNoticeStore } from "./notices";
import { followRefusal } from "./playlists";

/** Plays the whole list of a view, loaded or not, from one of its rows or from its start for null. */
export async function playView(view: View, from: ListStart | null): Promise<void> {
  // Rows moved or added here a moment ago play in the order the window shows.
  const pending = changesSettled();
  if (pending) await pending;
  try {
    await player.playList(viewSource(view), from);
  } catch (reason) {
    const code = commandError(reason);
    // The player bar shows that the player is gone.
    if (code === "playerUnavailable") return;
    useNoticeStore.getState().fail(code);
    followRefusal(view.kind === "playlist" ? view.playlist.id : null, code);
  }
}
