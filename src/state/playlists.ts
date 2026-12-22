// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { commandError, type CommandError } from "../ipc/invoke";
import {
  type AddOutcome,
  MAX_PLAYLIST_TRACKS,
  type OnDuplicates,
  type PlaylistCard,
  playlists,
} from "../ipc/playlists";
import {
  type ListedTrack,
  openPlaylist,
  refreshLibrary,
  updateOpenPlaylist,
  useBrowseStore,
  useTrackList,
} from "./browse";
import { changesFollow, inTurn, libraryChanged } from "./changes";
import { usePlaylists } from "./library";
import { useNoticeStore } from "./notices";
import { moveRows, type Place } from "./reorder";
import { offerTools } from "./tools";

/** A move that waits for the changes before it. */
interface UnsentMove {
  playlist: string;
  items: number[];
  before: number | null;
}

let unsentMove: UnsentMove | null = null;

function itemsOf(rows: readonly ListedTrack[]): number[] {
  return rows.flatMap((row) => (row.item === null ? [] : [row.item]));
}

function sameItems(a: readonly number[], b: readonly number[]): boolean {
  return a.length === b.length && a.every((item, index) => item === b[index]);
}

function isOpen(id: string): boolean {
  return openPlaylist()?.id === id;
}

function editCard(id: string, change: (card: PlaylistCard) => PlaylistCard) {
  const list = usePlaylists.getState();
  const open = openPlaylist();
  // The open view follows the list; only a card of a page that is not loaded is changed here.
  if (open?.id === id && !list.items.some((card) => card.id === id)) updateOpenPlaylist(change(open));
  list.edit((cards) => cards.map((card) => (card.id === id ? change(card) : card)));
}

/** A playlist without a chosen cover shows that of its first track, so the open one follows its rows. */
function followFirstTrack() {
  const open = openPlaylist();
  if (open === null || open.ownCover) return;
  const { items, complete } = useTrackList.getState();
  const [first] = items;
  // The row that comes first is still on its way.
  if (first === undefined && !complete) return;
  const cover = first?.track.cover ?? null;
  if (cover !== open.cover) editCard(open.id, (card) => ({ ...card, cover }));
}

useTrackList.subscribe((list, before) => {
  // Rows that come together with their view can be older than the card, and are read again then.
  if (list.source === before.source && list.items !== before.items) followFirstTrack();
});

/** Takes a playlist that is gone off the screen. */
function forget(id: string) {
  usePlaylists.getState().edit((cards) => cards.filter((card) => card.id !== id));
  if (isOpen(id)) useBrowseStore.getState().open({ kind: "all" });
}

/** What a refused change says about the lists on the screen: they are older than the library. */
export function followRefusal(id: string | null, code: CommandError) {
  if (code === "playlistMissing" && id !== null) {
    forget(id);
    void usePlaylists.getState().refresh();
  } else if (code === "listChanged") {
    void refreshLibrary();
  }
}

useTrackList.subscribe((list, before) => {
  const open = openPlaylist();
  if (open === null || list.error !== "playlistMissing" || before.error === list.error) return;
  useNoticeStore.getState().fail(list.error);
  followRefusal(open.id, list.error);
});

/**
 * Sends a change after the ones before it. `change` also puts its result on the screen, so that
 * no list is read between the answer and that. What the screen shows before the answer is edited
 * after this call: an edit asks for dropped rows again, and they have to wait for the change.
 */
async function send<T>(id: string | null, change: () => Promise<T>): Promise<T> {
  unsentMove = null;
  const answer = inTurn(change);
  // Rows on their way may be read before or after the change.
  usePlaylists.getState().edit((cards) => cards);
  if (id !== null && isOpen(id)) useTrackList.getState().edit((rows) => rows);
  try {
    return await answer;
  } catch (reason) {
    const code = commandError(reason);
    followRefusal(id, code);
    throw code;
  }
}

/** More tracks than any playlist holds are refused here: the command takes them for a broken call. */
function fits(trackIds: readonly string[]) {
  if (trackIds.length > MAX_PLAYLIST_TRACKS) throw "playlistFull" satisfies CommandError;
}

/** Makes a playlist of the tracks; it joins the end of the list, where the newest one is. */
export function createPlaylist(name: string, trackIds: string[]): Promise<PlaylistCard> {
  return send(null, async () => {
    fits(trackIds);
    const created = await playlists.create(name, trackIds);
    // While pages are left, the last of them brings it.
    if (usePlaylists.getState().complete) usePlaylists.getState().edit((cards) => [...cards, created]);
    return created;
  });
}

export function renamePlaylist(id: string, name: string): Promise<PlaylistCard> {
  return send(id, async () => {
    const renamed = await playlists.rename(id, name);
    // Its count is older than the changes that were shown while this one waited.
    editCard(id, (card) => ({ ...card, name: renamed.name }));
    return renamed;
  });
}

export function deletePlaylist(id: string): Promise<void> {
  return send(id, async () => {
    try {
      await playlists.delete(id);
    } catch (reason) {
      if (commandError(reason) !== "playlistMissing") throw reason;
    }
    forget(id);
  });
}

export function addToPlaylist(id: string, trackIds: string[], duplicates: OnDuplicates): Promise<AddOutcome> {
  return send(id, async () => {
    fits(trackIds);
    const outcome = await playlists.add(id, trackIds, duplicates);
    if (outcome.added > 0) {
      const wasEmpty = usePlaylists.getState().items.some((card) => card.id === id && card.trackCount === 0);
      editCard(id, (card) => ({ ...card, trackCount: card.trackCount + outcome.added }));
      if (isOpen(id)) {
        // A row moved to the end meanwhile will be behind the added ones, not among the loaded rows.
        if (changesFollow()) void useTrackList.getState().refresh();
        else useTrackList.getState().edit((rows) => rows, true);
      }
      // It has a first track now, and with it a cover.
      if (wasEmpty) void usePlaylists.getState().refresh();
    }
    return outcome;
  });
}

/** One cover is changed at a time: the system shows one file dialog, and a picture takes a moment to convert. */
export const useCoverChange = create<{ running: boolean }>(() => ({ running: false }));

/** Runs the only change of a cover there is. Null when another one runs, and when nothing was changed. */
async function changeCover(change: () => Promise<PlaylistCard | null>): Promise<PlaylistCard | null> {
  if (useCoverChange.getState().running) return null;
  useCoverChange.setState({ running: true });
  try {
    return await change();
  } catch (reason) {
    const code = commandError(reason);
    if (code !== "importUnavailable" || !(await offerTools())) useNoticeStore.getState().fail(code);
    return null;
  } finally {
    useCoverChange.setState({ running: false });
  }
}

/** Whether the playlist was deleted: a list that is loaded to its end does not have it. */
function isGone(id: string): boolean {
  const { items, complete } = usePlaylists.getState();
  return complete && !items.some((card) => card.id === id);
}

function showCover({ id, cover, ownCover }: PlaylistCard) {
  // Its name and count can be older than the changes that were shown while this one waited.
  editCard(id, (card) => ({ ...card, cover, ownCover }));
  followFirstTrack();
}

/**
 * Lets the user pick a picture for the cover. Not sent in turn with the other changes: they, and
 * every list that is read, would wait for as long as the file dialog is open.
 */
export function choosePlaylistCover(id: string): Promise<PlaylistCard | null> {
  return changeCover(async () => {
    const chosen = await playlists.chooseCover(id).catch((reason) => {
      followRefusal(id, commandError(reason));
      throw reason;
    });
    if (chosen === null || isGone(id)) return null;
    showCover(chosen);
    libraryChanged();
    return chosen;
  });
}

/** Takes the chosen cover away; the playlist shows that of its first track again. */
export function removePlaylistCover(id: string): Promise<PlaylistCard | null> {
  return changeCover(() =>
    send(id, async () => {
      const card = await playlists.removeCover(id);
      showCover(card);
      return card;
    }),
  );
}

/** Loads a playlist again whose rows show a change that was not made. */
async function undo(id: string, change: Promise<unknown>) {
  try {
    await change;
  } catch (reason) {
    const code = commandError(reason);
    useNoticeStore.getState().fail(code);
    // `send` has followed these two already.
    if (code === "playlistMissing" || code === "listChanged") return;
    if (isOpen(id)) void useTrackList.getState().refresh();
    void usePlaylists.getState().refresh();
  }
}

/** Takes rows out of the open playlist; they are gone at once and come back when that fails. */
export function removeFromPlaylist(id: string, rows: readonly ListedTrack[]): Promise<void> {
  const items = itemsOf(rows);
  const gone = new Set(rows.map((row) => row.id));
  const sent = send(id, () => playlists.remove(id, items));
  useTrackList.getState().edit((all) => all.filter((row) => !gone.has(row.id)));
  editCard(id, (card) => ({ ...card, trackCount: Math.max(0, card.trackCount - items.length) }));
  return undo(id, sent);
}

/** Moves rows of the open playlist, given in the order of the list; they are there at once. */
export function moveInPlaylist(id: string, rows: readonly ListedTrack[], place: Place): Promise<void> {
  const items = itemsOf(rows);
  const before = place.before?.item ?? null;
  const moved = new Set(rows.map((row) => row.id));
  const show = () => useTrackList.getState().edit((all) => moveRows(all, moved, place));
  // A held key moves the same rows many times before the first answer; only the last place counts.
  if (unsentMove?.playlist === id && sameItems(unsentMove.items, items)) {
    unsentMove.before = before;
    show();
    return Promise.resolve();
  }
  const move: UnsentMove = { playlist: id, items, before };
  const sent = send(id, () => {
    if (unsentMove === move) unsentMove = null;
    return playlists.move(id, items, move.before);
  });
  unsentMove = move;
  show();
  return undo(id, sent);
}
