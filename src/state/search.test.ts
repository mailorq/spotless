// SPDX-License-Identifier: GPL-3.0-or-later
import { library, type SearchResults, type TrackSummary } from "../ipc/library";
import { playlists } from "../ipc/playlists";
import { album, artist, deferred, pagesOf, playlist, track, tracks } from "../test-fixtures";
import { refreshLibrary, useBrowseStore, useTrackList, type View } from "./browse";
import { libraryChanged } from "./changes";
import { keepPlace } from "./leftView";
import { useAlbums, useArtists, usePlaylists } from "./library";
import { createPlaylist, deletePlaylist, renamePlaylist } from "./playlists";
import {
  clearSearch,
  expandCards,
  FIRST_CARDS,
  openFound,
  PAUSE_MS,
  retrySearch,
  showResults,
  typeQuery,
  useSearchStore,
} from "./search";
import { selectOnly, useSelectionStore } from "./selection";
import { openFromWall, useWallStore } from "./wall";

vi.mock("../ipc/library", () => ({
  MAX_PAGE: 500,
  MAX_QUERY: 200,
  library: {
    tracks: vi.fn(),
    albums: vi.fn(),
    artists: vi.fn(),
    albumTracks: vi.fn(),
    search: vi.fn(),
    searchTracks: vi.fn(),
  },
}));
vi.mock("../ipc/playlists", () => ({
  MAX_PLAYLIST_TRACKS: 100_000,
  playlists: { list: vi.fn(), create: vi.fn(), rename: vi.fn(), delete: vi.fn() },
}));

const all: View = { kind: "all" };
const store = () => useSearchStore.getState();
const view = () => useBrowseStore.getState().view;
const rows = () => useTrackList.getState().items.map((row) => row.track.id);
const flush = () => vi.advanceTimersByTimeAsync(0);
const pause = () => vi.advanceTimersByTimeAsync(PAUSE_MS);

function found(trackCount: number, cards: Partial<SearchResults> = {}): SearchResults {
  const none = { items: [], total: 0 };
  return { trackCount, albums: none, artists: none, playlists: none, ...cards };
}

/** Every search finds one track named after it, unless a test says otherwise. */
function answerByName() {
  vi.mocked(library.search).mockImplementation(async () => found(1));
  vi.mocked(library.searchTracks).mockImplementation(async (query) => [track(`found ${query}`)]);
}

async function search(text: string) {
  typeQuery(text);
  await pause();
}

describe("search", () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    vi.resetAllMocks();
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
    vi.mocked(library.albums).mockResolvedValue([]);
    vi.mocked(library.artists).mockResolvedValue([]);
    vi.mocked(library.albumTracks).mockResolvedValue([track("x")]);
    vi.mocked(playlists.list).mockResolvedValue([]);
    answerByName();
    clearSearch();
    useBrowseStore.getState().open(all);
    await usePlaylists.getState().open(playlists.list);
    await useAlbums.getState().open(library.albums);
    await useArtists.getState().open(library.artists);
    vi.mocked(library.tracks).mockClear();
  });

  afterEach(() => {
    clearSearch();
    vi.useRealTimers();
  });

  it("goes on when the playlist it was made from is deleted before the answer", async () => {
    vi.mocked(playlists.list).mockResolvedValue([playlist("pl1")]);
    vi.mocked(playlists.delete).mockResolvedValue(null);
    await usePlaylists.getState().open(playlists.list);
    useBrowseStore.setState({ view: { kind: "playlist", playlist: playlist("pl1") } });
    const answer = deferred<SearchResults>();
    vi.mocked(library.search).mockReturnValueOnce(answer.promise);
    await search("one");
    await deletePlaylist("pl1");
    expect(view()).toEqual(all);
    answer.resolve(found(1));
    await flush();
    expect(view()).toMatchObject({ kind: "search", query: "one" });
    clearSearch();
    expect(view()).toEqual(all);
  });

  describe("typing", () => {
    it("sends only the last of three quick letters, once the typing rests", async () => {
      typeQuery("b");
      await vi.advanceTimersByTimeAsync(PAUSE_MS - 1);
      typeQuery("bj");
      await vi.advanceTimersByTimeAsync(PAUSE_MS - 1);
      typeQuery("bjo");
      expect(library.search).not.toHaveBeenCalled();
      await pause();
      expect(library.search).toHaveBeenCalledExactlyOnceWith("bjo", FIRST_CARDS);
      expect(library.searchTracks).toHaveBeenCalledExactlyOnceWith("bjo", 500, 0);
      expect(view()).toEqual({ kind: "search", query: "bjo", trackCount: 1 });
      expect(rows()).toEqual(["found bjo"]);
    });

    it("keeps what is on the screen until the next results are there, and shows them at once", async () => {
      const answer = deferred<TrackSummary[]>();
      await search("one");
      selectOnly("found one");
      vi.mocked(library.searchTracks).mockReturnValueOnce(answer.promise);
      const seen: string[] = [];
      const stop = useTrackList.subscribe((list) => seen.push(list.items.map((row) => row.id).join(" ")));
      await search("one two");
      expect(view()).toMatchObject({ query: "one" });
      expect(rows()).toEqual(["found one"]);
      expect(store().results?.query).toBe("one");
      answer.resolve([track("late")]);
      await flush();
      stop();
      expect(view()).toMatchObject({ query: "one two" });
      expect(store().results?.query).toBe("one two");
      expect(seen).not.toContain("");
      expect(rows()).toEqual(["late"]);
      expect(useSelectionStore.getState().ids.size).toBe(0);
      expect(useBrowseStore.getState().start).toEqual({ offset: 0, row: 0 });
    });

    it("drops the answer of an older search that comes after the newer one", async () => {
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      await search("a");
      await search("ab");
      expect(rows()).toEqual(["found ab"]);
      slow.resolve([track("found a")]);
      await flush();
      expect(rows()).toEqual(["found ab"]);
      expect(view()).toMatchObject({ query: "ab" });
    });

    it("drops the failure of an older search too", async () => {
      const slow = deferred<SearchResults>();
      vi.mocked(library.search).mockReturnValueOnce(slow.promise);
      await search("a");
      await search("ab");
      slow.reject("storageFailed");
      await flush();
      expect(store().results).toMatchObject({ query: "ab", error: null });
    });

    it("asks for nothing when only spaces differ", async () => {
      await search("blue train");
      await search("  blue   train ");
      expect(library.search).toHaveBeenCalledOnce();
      expect(library.searchTracks).toHaveBeenCalledOnce();
      expect(store().text).toBe("  blue   train ");
    });

    it("goes back to the shown words without a search, also while other ones are on their way", async () => {
      await search("blue");
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      await search("blues");
      typeQuery("blue");
      slow.resolve([track("found blues")]);
      await pause();
      expect(rows()).toEqual(["found blue"]);
      expect(library.search).toHaveBeenCalledTimes(2);
    });

    it("does not send a search twice while its answer is awaited", async () => {
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      await search("blue");
      await search("blue ");
      showResults(null);
      slow.resolve([track("a")]);
      await flush();
      expect(library.search).toHaveBeenCalledOnce();
      expect(rows()).toEqual(["a"]);
    });

    it("takes 200 characters and counts an emoji as one", async () => {
      await search("🎵".repeat(200) + "x");
      expect(store().text).toBe("🎵".repeat(200));
      expect(library.search).toHaveBeenCalledWith("🎵".repeat(200), FIRST_CARDS);
    });

    it("does not search for spaces", async () => {
      await search("   ");
      expect(library.search).not.toHaveBeenCalled();
      expect(view()).toEqual(all);
      expect(store().text).toBe("   ");
    });

    it("sends the search at once when the results are asked for", async () => {
      typeQuery("blue");
      showResults("first");
      await flush();
      expect(rows()).toEqual(["found blue"]);
      expect(store().focus).toBe("first");
      await pause();
      expect(library.search).toHaveBeenCalledOnce();
    });

    it("does not move the focus to results when the typing goes on before they arrive", async () => {
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      typeQuery("blue");
      showResults("first");
      typeQuery("blues");
      slow.resolve([track("a")]);
      await flush();
      expect(rows()).toEqual(["a"]);
      expect(store().focus).toBeNull();
    });
  });

  describe("the way out and back", () => {
    it("returns to the view it was made from, with its rows and its place", async () => {
      await flush();
      keepPlace(all, { offset: 300, row: 2 });
      await search("a");
      await search("ab");
      clearSearch();
      expect(store()).toEqual({ text: "", results: null, opened: null, focus: null });
      expect(view()).toEqual(all);
      expect(useBrowseStore.getState().start).toEqual({ offset: 300, row: 2 });
      expect(rows()).toEqual(["t0", "t1", "t2"]);
      expect(library.tracks).not.toHaveBeenCalled();
    });

    it("stays where it is when the field is cleared before the search is answered", async () => {
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      await search("a");
      clearSearch();
      slow.resolve([track("late")]);
      await flush();
      expect(view()).toEqual(all);
      expect(store().results).toBeNull();
    });

    it("comes back to the same results after a card was opened, without a search", async () => {
      vi.mocked(library.search).mockResolvedValue(found(2, { albums: { items: [album("al1")], total: 1 } }));
      vi.mocked(library.searchTracks).mockResolvedValue(tracks(2));
      await search("blue");
      const { results } = store();
      keepPlace(view(), { offset: 120, row: 1 });
      openFound({ kind: "album", album: album("al1") });
      await flush();
      expect(rows()).toEqual(["x"]);
      expect(store()).toMatchObject({ text: "blue", opened: "album:al1" });
      showResults("left");
      expect(view()).toEqual({ kind: "search", query: "blue", trackCount: 2 });
      expect(useBrowseStore.getState().start).toEqual({ offset: 120, row: 1 });
      expect(rows()).toEqual(["t0", "t1"]);
      expect(store().results).toBe(results);
      expect(store()).toMatchObject({ opened: "album:al1", focus: "left" });
      await flush();
      expect(library.search).toHaveBeenCalledOnce();
      clearSearch();
      expect(view()).toEqual(all);
    });

    it("ends on the tracks when the wall it began on turned out to have no albums", async () => {
      useAlbums.setState({ items: [], complete: false, error: "storageFailed" });
      useBrowseStore.getState().open({ kind: "albums" });
      await search("blue");
      useAlbums.setState({ complete: true, error: null });
      clearSearch();
      expect(view()).toEqual(all);
    });

    it("leads back to the results from an album that was open from the wall before", async () => {
      openFromWall(album("al1"));
      await search("blue");
      expect(useWallStore.getState().opened).toBe("album:al1");
      openFound({ kind: "album", album: album("al1") });
      expect(useWallStore.getState().opened).toBeNull();
      expect(store().opened).toBe("album:al1");
    });

    it("keeps an album that was opened from the results when the field is cleared", async () => {
      await search("blue");
      openFound({ kind: "album", album: album("al1") });
      clearSearch();
      expect(view()).toMatchObject({ kind: "album" });
      expect(store().results).toBeNull();
    });

    it("returns to the album when other words were typed over it", async () => {
      await search("blue");
      openFound({ kind: "album", album: album("al1") });
      await flush();
      await search("blues");
      expect(view()).toMatchObject({ query: "blues" });
      clearSearch();
      expect(view()).toMatchObject({ kind: "album" });
      expect(rows()).toEqual(["x"]);
    });

    it("forgets the opened card when the results are left another way", async () => {
      await search("blue");
      openFound({ kind: "album", album: album("al1") });
      showResults("left");
      expect(store().opened).toBe("album:al1");
      useBrowseStore.getState().open({ kind: "album", album: album("al2") });
      showResults("left");
      expect(store().opened).toBeNull();
    });

    it("gives up the search when another view is opened before the answer", async () => {
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      await search("blue");
      useBrowseStore.getState().open({ kind: "album", album: album("al1") });
      slow.resolve([track("late")]);
      await flush();
      expect(rows()).toEqual(["x"]);
      showResults(null);
      await flush();
      expect(rows()).toEqual(["found blue"]);
    });
  });

  describe("failure", () => {
    it("says that the search failed and tries it again", async () => {
      vi.mocked(library.search).mockRejectedValueOnce("storageFailed");
      await search("blue");
      expect(view()).toMatchObject({ kind: "search", query: "blue" });
      expect(rows()).toEqual([]);
      expect(store().results).toMatchObject({ found: null, error: "storageFailed" });
      retrySearch();
      expect(store().results).toMatchObject({ found: null, error: null });
      await flush();
      expect(rows()).toEqual(["found blue"]);
      clearSearch();
      expect(view()).toEqual(all);
    });

    it("keeps the results when their cards cannot be read again, and says so", async () => {
      await search("blue");
      vi.mocked(library.search).mockRejectedValueOnce("storageFailed");
      libraryChanged();
      await flush();
      expect(store().results).toMatchObject({ found: { trackCount: 1 }, error: "storageFailed" });
      retrySearch();
      await flush();
      expect(store().results).toMatchObject({ found: { trackCount: 1 }, error: null });
      expect(library.searchTracks).toHaveBeenCalledOnce();
    });
  });

  it("tells an empty library from words that are not in it", async () => {
    vi.mocked(library.search).mockResolvedValue(found(0));
    vi.mocked(library.searchTracks).mockResolvedValue([]);
    await search("blue");
    expect(library.tracks).toHaveBeenCalledExactlyOnceWith(1, 0);
    expect(store().results?.libraryEmpty).toBe(false);
    vi.mocked(library.tracks).mockResolvedValue([]);
    await search("blues");
    expect(store().results?.libraryEmpty).toBe(true);
  });

  describe("staying current", () => {
    it("reads cards and tracks again in place after an import", async () => {
      await search("blue");
      const { start } = useBrowseStore.getState();
      vi.mocked(library.search).mockResolvedValue(found(2, { artists: { items: [artist("ar1")], total: 1 } }));
      vi.mocked(library.searchTracks).mockResolvedValue([track("found blue"), track("new")]);
      const { source } = useTrackList.getState();
      await refreshLibrary();
      await flush();
      expect(view()).toEqual({ kind: "search", query: "blue", trackCount: 2 });
      expect(rows()).toEqual(["found blue", "new"]);
      expect(store().results?.found?.artists.total).toBe(1);
      expect(useBrowseStore.getState().start).toBe(start);
      expect(useTrackList.getState().source).toBe(source);
    });

    it("reads the cards again after a playlist is made, renamed and deleted", async () => {
      await search("blue");
      const totals: number[] = [];
      const answers = async (total: number, change: Promise<unknown>) => {
        vi.mocked(library.search).mockResolvedValue(found(1, { playlists: { items: [playlist("pl1")], total } }));
        await change;
        await flush();
        totals.push(store().results?.found?.playlists.total ?? -1);
      };
      vi.mocked(playlists.create).mockResolvedValue(playlist("pl1"));
      vi.mocked(playlists.rename).mockResolvedValue(playlist("pl1", { name: "Blue" }));
      vi.mocked(playlists.delete).mockResolvedValue(null);
      await answers(1, createPlaylist("Blue", []));
      await answers(2, renamePlaylist("pl1", "Blue"));
      await answers(3, deletePlaylist("pl1"));
      expect(totals).toEqual([1, 2, 3]);
      expect(view()).toMatchObject({ kind: "search" });
    });

    it("reads results again that were left before a change", async () => {
      await search("blue");
      openFound({ kind: "album", album: album("al1") });
      await flush();
      vi.mocked(library.search).mockClear();
      libraryChanged();
      await flush();
      expect(library.search).not.toHaveBeenCalled();
      vi.mocked(library.search).mockResolvedValue(found(5));
      showResults("left");
      expect(rows()).toEqual(["found blue"]);
      await flush();
      expect(library.search).toHaveBeenCalledOnce();
      expect(view()).toMatchObject({ trackCount: 5 });
    });

    it("counts the tracks again when the results were left while they were being read", async () => {
      await search("blue");
      const slow = deferred<SearchResults>();
      vi.mocked(library.search).mockReturnValueOnce(slow.promise);
      libraryChanged();
      openFound({ kind: "album", album: album("al1") });
      vi.mocked(library.search).mockResolvedValue(found(7));
      slow.resolve(found(7));
      await flush();
      showResults("left");
      await flush();
      expect(view()).toMatchObject({ kind: "search", trackCount: 7 });
    });

    it("does not lose a change that comes while the search is on its way", async () => {
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      await search("blue");
      libraryChanged();
      slow.resolve([track("old")]);
      await flush();
      expect(library.search).toHaveBeenCalledTimes(2);
      expect(rows()).toEqual(["found blue"]);
    });

    it("waits for the changes that are on their way", async () => {
      const made = deferred<ReturnType<typeof playlist>>();
      vi.mocked(playlists.create).mockReturnValue(made.promise);
      const change = createPlaylist("Blue", []);
      await search("blue");
      expect(library.search).not.toHaveBeenCalled();
      made.resolve(playlist("pl1"));
      await change;
      await flush();
      expect(library.search).toHaveBeenCalledOnce();
      expect(view()).toMatchObject({ query: "blue" });
    });
  });

  it("leaves a newer search on its way when a failed one is tried again", async () => {
    vi.mocked(library.search).mockRejectedValueOnce("storageFailed");
    await search("a");
    expect(store().results?.found).toBeNull();
    const slow = deferred<SearchResults>();
    vi.mocked(library.search).mockReturnValueOnce(slow.promise);
    await search("blue");
    retrySearch();
    slow.resolve(found(1));
    await flush();
    expect(view()).toMatchObject({ kind: "search", query: "blue" });
    expect(library.search).toHaveBeenCalledTimes(2);
  });

  it("does not drop the next search when the library changes while it is on its way", async () => {
    await search("blue");
    const slow = deferred<SearchResults>();
    vi.mocked(library.search).mockReturnValueOnce(slow.promise);
    await search("blues");
    libraryChanged();
    await flush();
    slow.resolve(found(1));
    await flush();
    expect(view()).toMatchObject({ kind: "search", query: "blues" });
  });

  it("reads all the cards when they are asked for while fewer are on their way", async () => {
    const albums = (count: number, limit: number) => ({
      items: Array.from({ length: Math.min(count, limit) }, (_, index) => album(`al${index}`)),
      total: count,
    });
    let total = 5;
    vi.mocked(library.search).mockImplementation(async (_, limit) => found(1, { albums: albums(total, limit) }));
    await search("blue");
    total = 30;
    const slow = deferred<SearchResults>();
    vi.mocked(library.search).mockReturnValueOnce(slow.promise);
    libraryChanged();
    await flush();
    expandCards("albums", true);
    slow.resolve(found(1, { albums: albums(total, FIRST_CARDS) }));
    await flush();
    expect(store().results?.found?.albums.items).toHaveLength(30);
    expect(library.search).toHaveBeenCalledTimes(3);
  });

  it("asks for more cards only when a kind has more than were read, and folds them for other words", async () => {
    const albums = Array.from({ length: 30 }, (_, index) => album(`al${index}`));
    vi.mocked(library.search).mockImplementation(async (_, limit) =>
      found(0, {
        albums: { items: albums.slice(0, limit), total: 30 },
        artists: { items: [artist("ar1"), artist("ar2")], total: 2 },
      }),
    );
    vi.mocked(library.searchTracks).mockResolvedValue([]);
    await search("a");
    expandCards("artists", true);
    await flush();
    expect(library.search).toHaveBeenCalledOnce();
    expandCards("albums", true);
    await flush();
    expect(library.search).toHaveBeenLastCalledWith("a", 500);
    expect(store().results?.found?.albums.items).toHaveLength(30);
    expandCards("artists", false);
    expect([...(store().results?.expanded ?? [])]).toEqual(["albums"]);
    await search("ab");
    expect(store().results?.expanded.size).toBe(0);
  });
});
