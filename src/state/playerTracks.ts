// SPDX-License-Identifier: GPL-3.0-or-later
// The player bar and the queue show their tracks with what the lists have loaded. A list plays on
// past its loaded pages, and an import can change a track whose list is closed, so such tracks are
// read by their ids.
import { library } from "../ipc/library";
import { useLibraryStore } from "./library";
import { usePlayerStore } from "./player";

/** Upcoming entries the queue shows; the rest is summarized until the list is virtualized. */
export const VISIBLE_UPCOMING = 200;

/** The tracks asked for since the library changed; every change starts another set. */
let asked = new Set<string>();
/** After a change any track known from before it may be outdated, also one of a closed list. */
let changed = false;

function shownTracks(): string[] {
  const { state, queue } = usePlayerStore.getState();
  const upcoming = queue?.upcoming.slice(0, VISIBLE_UPCOMING) ?? [];
  const entries = [state?.current, queue?.current, ...upcoming];
  return [...new Set(entries.flatMap((entry) => (entry ? [entry.trackId] : [])))];
}

/** Reads the tracks shown that are not known yet, all in one request. */
async function readUnknown(): Promise<void> {
  const { byId, remember } = useLibraryStore.getState();
  const since = asked;
  const ids = shownTracks().filter((id) => !since.has(id) && (changed || !byId.has(id)));
  if (ids.length === 0) return;
  ids.forEach((id) => since.add(id));
  try {
    const tracks = await library.tracksById(ids);
    // An answer from before a change does not replace what was read after it.
    if (since === asked) remember(tracks);
  } catch {
    // What is known stays on the screen; the next change of the queue asks again.
    ids.forEach((id) => since.delete(id));
  }
}

/** Reads the tracks shown again after a change of the library. */
export function refreshPlayerTracks(): Promise<void> {
  asked = new Set();
  changed = true;
  return readUnknown();
}

/** Reads the tracks that come into sight and are in no loaded list. */
export function followPlayerTracks(): () => void {
  asked = new Set();
  changed = false;
  void readUnknown();
  return usePlayerStore.subscribe((now, before) => {
    if (now.queue === before.queue && now.state?.current?.trackId === before.state?.current?.trackId) return;
    void readUnknown();
  });
}
