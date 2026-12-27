// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { commandError } from "../ipc/invoke";
import { type ListStart, MAX_QUEUE, player } from "../ipc/player";
import { type ListedTrack, type TrackView, viewKey, viewSource } from "./browse";
import { changesSettled } from "./changes";
import { useNoticeStore } from "./notices";
import { followRefusal } from "./playlists";

const SOURCE_KEY = "spotless.queueSource";

function storedSource(): string | null {
  try {
    return localStorage.getItem(SOURCE_KEY);
  } catch {
    return null;
  }
}

/**
 * The view the queue was started from, by its key: only its own button pauses instead of starting
 * over. Kept across starts, as the queue is.
 */
export const useQueueSource = create<{ key: string | null }>(() => ({ key: storedSource() }));

function queuedFrom(key: string | null) {
  useQueueSource.setState({ key });
  try {
    if (key === null) localStorage.removeItem(SOURCE_KEY);
    else localStorage.setItem(SOURCE_KEY, key);
  } catch {
    // It still holds until the application closes.
  }
}

/** Counts the choices of what to play, so one that had to wait does not replace a later one. */
let choices = 0;

/** Plays the whole list of a view, loaded or not, from one of its rows or from its start for null. */
export async function playView(view: TrackView, from: ListStart | null): Promise<void> {
  const choice = (choices += 1);
  // Rows moved or added here a moment ago play in the order the window shows.
  const pending = changesSettled();
  if (pending) await pending;
  if (choice !== choices) return;
  try {
    await player.playList(viewSource(view), from);
    if (choice === choices) queuedFrom(viewKey(view));
  } catch (reason) {
    report(reason);
    followRefusal(view.kind === "playlist" ? view.playlist.id : null, commandError(reason));
  }
}

function report(reason: unknown) {
  const code = commandError(reason);
  // The player bar shows that the player is gone.
  if (code !== "playerUnavailable") useNoticeStore.getState().fail(code);
}

/** More tracks than a queue holds are refused as a whole, so only the first of them go. */
function trackIds(rows: readonly ListedTrack[]): string[] {
  return rows.slice(0, MAX_QUEUE).map((row) => row.track.id);
}

/** Plays exactly these rows, in the order given. */
export function playRows(rows: readonly ListedTrack[]): Promise<void> {
  choices += 1;
  queuedFrom(null);
  return player.playTracks(trackIds(rows), 0).catch(report);
}

export function playRowsNext(rows: readonly ListedTrack[]): Promise<void> {
  return player.playNext(trackIds(rows)).catch(report);
}

export function enqueueRows(rows: readonly ListedTrack[]): Promise<void> {
  return player.enqueue(trackIds(rows)).catch(report);
}
