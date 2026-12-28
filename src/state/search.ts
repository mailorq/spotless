// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { commandError, type CommandError } from "../ipc/invoke";
import { library, MAX_PAGE, MAX_QUERY, type SearchResults } from "../ipc/library";
import { type ListedTrack, rowsOf, useBrowseStore, useTrackList, type View, viewKey } from "./browse";
import { changesSettled, followLibrary, libraryVersion } from "./changes";
import { type LeftView, leaveView, returnTo } from "./leftView";
import { isDeleted } from "./library";
import { PAGE_SIZE } from "./paged";
import { useWallStore } from "./wall";

/** How long the typing rests before the search is sent. */
export const PAUSE_MS = 200;
/** Cards of each kind to ask for at first: more than one row of a wide window holds. */
export const FIRST_CARDS = 24;

export type CardKind = "albums" | "artists" | "playlists";

export interface Results {
  query: string;
  /** null when the search failed, and while it is tried again. */
  found: SearchResults | null;
  /** Of the search, or of the last attempt to read the cards again. */
  error: CommandError | null;
  /** Nothing was found because there is nothing in the library. */
  libraryEmpty: boolean;
  /** The kinds that show all their cards rather than one row of them. */
  expanded: ReadonlySet<CardKind>;
}

/** What takes the focus once the results are on the screen: the first of them, or what had it there before. */
export type ResultsFocus = "first" | "left";

interface SearchStore {
  /** What the field holds. It stays when another view opens. */
  text: string;
  /** The last search that was answered; it stays too, until the field is cleared. */
  results: Results | null;
  /** The key of the view that was opened by its card. */
  opened: string | null;
  focus: ResultsFocus | null;
}

const NOTHING = { results: null, opened: null, focus: null };

export const useSearchStore = create<SearchStore>(() => ({ text: "", ...NOTHING }));

let timer: ReturnType<typeof setTimeout> | undefined;
/** Counts the requests, so that only the answer to the last one reaches the screen. */
let calls = 0;
/** The search that is not answered yet; the view that was open stays on the screen meanwhile. */
let awaited: { query: string; focus: ResultsFocus | null } | null = null;
/** The version of the library the cards were read from; null when more of them are wanted. */
let cardsVersion: number | null = null;
/** The view the last search was made from. */
let before: LeftView | null = null;
/** The results while another view is open. */
let left: LeftView | null = null;

function wordsOf(text: string): string {
  return text.trim().split(/\s+/).join(" ");
}

function resultsOpen(): boolean {
  return useBrowseStore.getState().view.kind === "search";
}

function isAnswered(query: string): boolean {
  const { results } = useSearchStore.getState();
  return results !== null && results.query === query && results.found !== null;
}

/** Drops the search that waits for a pause and the one that waits for its answer. */
function dropPending() {
  clearTimeout(timer);
  if (awaited === null) return;
  awaited = null;
  calls += 1;
}

/** Resolves once no change is on its way: an answer between two of them would show half of them. */
async function settled() {
  for (let wait = changesSettled(); wait !== null; wait = changesSettled()) await wait;
}

async function readCards(query: string, limit: number) {
  const found = await library.search(query, limit);
  const { trackCount, albums, artists, playlists } = found;
  const nothing = trackCount + albums.total + artists.total + playlists.total === 0;
  return { found, libraryEmpty: nothing && (await library.tracks(1, 0)).length === 0 };
}

/** Puts an answer on the screen at once: its cards, its tracks and the view that shows them. */
function show(results: Results, items: ListedTrack[]) {
  const focus = awaited?.focus ?? null;
  const { view, open } = useBrowseStore.getState();
  awaited = null;
  if (view.kind !== "search") before = leaveView(view);
  useSearchStore.setState({ results, opened: null, focus });
  open(
    { kind: "search", query: results.query, trackCount: results.found?.trackCount ?? 0 },
    { items, offset: items.length, complete: items.length < PAGE_SIZE },
  );
  left = null;
}

async function run(query: string, focus: ResultsFocus | null): Promise<void> {
  const call = (calls += 1);
  awaited = { query, focus };
  const expanded: ReadonlySet<CardKind> = new Set();
  try {
    await settled();
    if (call !== calls) return;
    const version = libraryVersion();
    const [cards, items] = await Promise.all([
      readCards(query, FIRST_CARDS),
      rowsOf({ kind: "search", query })(PAGE_SIZE, 0),
    ]);
    if (call !== calls) return;
    cardsVersion = version;
    show({ query, ...cards, error: null, expanded }, items);
    if (version === libraryVersion()) return;
    void useTrackList.getState().refresh();
    void catchUp();
  } catch (reason) {
    if (call === calls) show({ query, found: null, error: commandError(reason), libraryEmpty: false, expanded }, []);
  }
}

function cardsWanted(results: Results | null): number {
  return results !== null && results.expanded.size > 0 ? MAX_PAGE : FIRST_CARDS;
}

/**
 * Reads the cards of the open results again in place when they are older than the library or
 * fewer than wanted. The tracks are a list like any other and follow the library by themselves.
 */
async function catchUp(): Promise<void> {
  const { results } = useSearchStore.getState();
  if (awaited !== null || !resultsOpen() || !results?.found || cardsVersion === libraryVersion()) return;
  const call = (calls += 1);
  try {
    await settled();
    if (call !== calls) return;
    const version = libraryVersion();
    const limit = cardsWanted(useSearchStore.getState().results);
    const cards = await readCards(results.query, limit);
    if (call !== calls) return;
    // All of a kind may have been asked for in the meantime.
    const tooFew = limit < cardsWanted(useSearchStore.getState().results);
    cardsVersion = tooFew ? null : version;
    changeResults(() => ({ ...cards, error: null }));
    const { trackCount } = cards.found;
    useBrowseStore.setState(({ view }) => (view.kind === "search" ? { view: { ...view, trackCount } } : {}));
    if (tooFew) void catchUp();
  } catch (reason) {
    if (call === calls) changeResults(() => ({ error: commandError(reason) }));
  }
}

function changeResults(change: (results: Results) => Partial<Results>) {
  useSearchStore.setState(({ results }) => (results ? { results: { ...results, ...change(results) } } : {}));
}

/** Takes what the user typed; the search follows once the typing rests. */
export function typeQuery(typed: string) {
  // As many characters as the search takes, counted like it does: an emoji is one of them.
  const text = [...typed].slice(0, MAX_QUERY).join("");
  useSearchStore.setState({ text });
  clearTimeout(timer);
  if (awaited !== null) awaited.focus = null;
  const query = wordsOf(text);
  if (query === "") leaveSearch();
  else if (resultsOpen() && isAnswered(query)) showResults(null);
  else timer = setTimeout(() => showResults(null), PAUSE_MS);
}

/**
 * Goes to the results for what the field holds: as they were left when they are known, else by
 * a search that does not wait for a pause.
 */
export function showResults(focus: ResultsFocus | null) {
  clearTimeout(timer);
  const query = wordsOf(useSearchStore.getState().text);
  if (query === "") return;
  if (!isAnswered(query)) {
    if (awaited?.query === query) awaited.focus = focus ?? awaited.focus;
    else void run(query, focus);
    return;
  }
  dropPending();
  if (left !== null) {
    const results = left;
    left = null;
    returnTo(results);
  }
  if (focus !== null) useSearchStore.setState({ focus });
  void catchUp();
}

/** Tries again what failed: the search, or reading the cards again. */
export function retrySearch() {
  const { results } = useSearchStore.getState();
  if (results === null) return;
  changeResults(() => ({ error: null }));
  // The answer to a newer search takes the place of these results.
  if (awaited !== null) return;
  if (results.found === null) void run(results.query, null);
  else void catchUp();
}

/** Ends the search. The view it was made from takes the place of the results; another one stays. */
function leaveSearch() {
  dropPending();
  if (resultsOpen()) {
    if (before === null) useBrowseStore.getState().open({ kind: "all" });
    else returnTo(before);
  }
  before = null;
  left = null;
  useSearchStore.setState(NOTHING);
}

export function clearSearch() {
  typeQuery("");
}

/** Opens a card of the results. */
export function openFound(view: View) {
  // The way back from it leads to the results, whatever it was opened from before.
  useWallStore.setState({ opened: null });
  useBrowseStore.getState().open(view);
  useSearchStore.setState({ opened: viewKey(view) });
}

/** Shows every card of a kind, or one row of them again. */
export function expandCards(kind: CardKind, all: boolean) {
  const found = useSearchStore.getState().results?.found?.[kind];
  if (!found) return;
  changeResults(({ expanded }) => {
    const next = new Set(expanded);
    if (all) next.add(kind);
    else next.delete(kind);
    return { expanded: next };
  });
  if (all && found.items.length < Math.min(found.total, MAX_PAGE)) {
    cardsVersion = null;
    void catchUp();
  }
}

useBrowseStore.subscribe(({ view }, { view: last }) => {
  if (view.kind === "search" || viewKey(view) === viewKey(last)) return;
  // All tracks take the place of a deleted playlist; the user did not leave the search for them.
  if (last.kind !== "playlist" || !isDeleted(last.playlist.id)) dropPending();
  if (last.kind !== "search") return;
  // Cards on their way would change the results apart from the view that is kept here.
  calls += 1;
  // The view changes before the track list does, so the rows of the results are still there.
  left = leaveView(last);
  useSearchStore.setState({ opened: null, focus: null });
});

followLibrary(() => void catchUp());
