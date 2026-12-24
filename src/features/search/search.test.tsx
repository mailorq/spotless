// SPDX-License-Identifier: GPL-3.0-or-later
// The field and the results together, with the view they replace.
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useKeptFocus } from "../../app/keptFocus";
import { Notices } from "../../app/Notices";
import { OpenView } from "../../app/OpenView";
import { library, type SearchResults, type TrackSummary } from "../../ipc/library";
import { player } from "../../ipc/player";
import { playlists } from "../../ipc/playlists";
import { refreshLibrary, useBrowseStore, useTrackList } from "../../state/browse";
import { useAlbums, useArtists, usePlaylists } from "../../state/library";
import { useNoticeStore } from "../../state/notices";
import { usePlaylistDialogs } from "../../state/playlistDialogs";
import { deletePlaylist } from "../../state/playlists";
import { clearSearch, PAUSE_MS } from "../../state/search";
import { selectedRows } from "../../state/selection";
import { album, artist, deferred, pagesOf, playlist, track, tracks } from "../../test-fixtures";
import { PlaylistDialogs } from "../playlists/PlaylistDialogs";
import { SearchField } from "./SearchField";

vi.mock("../../ipc/library", () => ({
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
vi.mock("../../ipc/player", () => ({ MAX_QUEUE: 100_000, player: { playList: vi.fn(), toggle: vi.fn() } }));
vi.mock("../../ipc/playlists", () => ({
  MAX_PLAYLIST_TRACKS: 100_000,
  playlists: { list: vi.fn(), delete: vi.fn() },
}));

function Page() {
  useKeptFocus();
  return (
    <>
      <SearchField />
      <main id="main" tabIndex={-1}>
        <OpenView />
      </main>
      <PlaylistDialogs />
      <Notices />
    </>
  );
}

const albums = (count: number) => Array.from({ length: count }, (_, index) => album(`al${index}`));

/** Answers every search the same way, with pages and limits like the real one. */
function answer(items: TrackSummary[], cards: { albums?: number; artists?: number; playlists?: number } = {}) {
  const cut = <T,>(all: T[], limit: number) => ({ items: all.slice(0, limit), total: all.length });
  const some = <T,>(count: number | undefined, make: (id: string) => T, prefix: string) =>
    Array.from({ length: count ?? 0 }, (_, index) => make(`${prefix}${index}`));
  vi.mocked(library.search).mockImplementation(
    async (_, limit): Promise<SearchResults> => ({
      trackCount: items.length,
      albums: cut(albums(cards.albums ?? 0), limit),
      artists: cut(some(cards.artists, artist, "ar"), limit),
      playlists: cut(some(cards.playlists, playlist, "pl"), limit),
    }),
  );
  vi.mocked(library.searchTracks).mockImplementation(async (_, limit, offset) => items.slice(offset, offset + limit));
}

const field = () => screen.getByRole<HTMLInputElement>("searchbox", { name: "Search your library" });
const rows = () => screen.queryAllByRole("row").filter((row) => row.hasAttribute("data-index"));
const cardsOf = (kind: string) => within(screen.getByRole("listbox", { name: kind })).getAllByRole("option");
const names = (elements: HTMLElement[]) => elements.map((element) => element.getAttribute("aria-label"));
const heading = () => screen.getByRole("heading", { level: 2 }).textContent;

const later = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
/** Long enough for answers and the scroll work of the list, but not for an announcement. */
const settle = () => later(50);

/** The cards are read again after the change has been answered, so both are waited for at once. */
const change = (run: () => Promise<unknown>) =>
  act(async () => {
    await run();
    await vi.advanceTimersByTimeAsync(50);
  });

async function search(text: string) {
  fireEvent.change(field(), { target: { value: text } });
  await later(PAUSE_MS);
  await settle();
}

/** Moves the focus like the browser does, with the events jsdom sends for it. */
const press = async (key: string, init: KeyboardEventInit = {}) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key, ...init });
  await settle();
};

describe("searching the library", () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    vi.resetAllMocks();
    vi.mocked(player.playList).mockResolvedValue(undefined);
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(30, 1000)));
    vi.mocked(library.albums).mockResolvedValue([]);
    vi.mocked(library.artists).mockResolvedValue([]);
    vi.mocked(library.albumTracks).mockResolvedValue([track("on the album")]);
    vi.mocked(playlists.list).mockResolvedValue([]);
    answer(tracks(40), { albums: 6, artists: 1, playlists: 2 });
    clearSearch();
    usePlaylistDialogs.setState({ dialog: null, focusAfter: null });
    useNoticeStore.setState({ notice: null, announcement: null });
    useBrowseStore.getState().open({ kind: "all" });
    void usePlaylists.getState().open(playlists.list);
    void useAlbums.getState().open(library.albums);
    void useArtists.getState().open(library.artists);
    render(<Page />);
    await settle();
  });

  afterEach(() => {
    act(() => clearSearch());
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("offers a named field in a search landmark, and a button to clear it once it has text", () => {
    expect(within(screen.getByRole("search")).getByRole("searchbox")).toBe(field());
    expect(screen.queryByRole("button", { name: "Clear the search" })).not.toBeInTheDocument();
    fireEvent.change(field(), { target: { value: "b" } });
    expect(screen.getByRole("button", { name: "Clear the search" })).toBeInTheDocument();
  });

  it("shows what was searched for, how many tracks there are, the cards of every kind and the tracks", async () => {
    await search("blue");
    expect(heading()).toBe("Results for “blue”");
    expect(screen.getByText("40 tracks")).toBeInTheDocument();
    expect(names(cardsOf("Albums"))[0]).toBe("Album al0, Album • Artist");
    expect(names(cardsOf("Artists"))).toEqual(["Artist ar0, Artist"]);
    expect(names(cardsOf("Playlists"))).toEqual(["Playlist pl0, Playlist", "Playlist pl1, Playlist"]);
    expect(screen.getByRole("grid", { name: "Results for “blue”" })).toHaveAttribute("aria-rowcount", "41");
    expect(rows()[0]).toHaveTextContent("Track t0");
  });

  it("shows the covers of what was found", async () => {
    mockConvertFileSrc("windows");
    vi.mocked(library.search).mockResolvedValue({
      trackCount: 1,
      albums: { items: [album("al0", { cover: "c1" })], total: 1 },
      artists: { items: [artist("ar0")], total: 1 },
      playlists: { items: [playlist("pl0", { cover: "c2" })], total: 1 },
    });
    await search("blue");
    const picture = (kind: string) => cardsOf(kind)[0]!.querySelector("img")?.getAttribute("src");
    expect(picture("Albums")).toBe("http://cover.localhost/c1-small");
    expect(picture("Artists")).toBeUndefined();
    expect(picture("Playlists")).toBe("http://cover.localhost/c2-small");
  });

  it("keeps the old results until the new ones arrive", async () => {
    await search("blue");
    const slow = deferred<TrackSummary[]>();
    vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
    await search("blues");
    expect(field()).toHaveValue("blues");
    expect(heading()).toBe("Results for “blue”");
    expect(rows()[0]).toHaveTextContent("Track t0");
    slow.resolve([track("new")]);
    await settle();
    expect(heading()).toBe("Results for “blues”");
    expect(rows()).toHaveLength(1);
  });

  it("starts the next results at their top, with the first row as the tab stop", async () => {
    await search("blue");
    const scroller = document.querySelector(".view__scroller")!;
    scroller.scrollTop = 900;
    fireEvent.scroll(scroller);
    fireEvent.click(rows().at(-1)!);
    await settle();
    expect(selectedRows()).toHaveLength(1);
    await search("blues");
    expect(document.querySelector(".view__scroller")!.scrollTop).toBe(0);
    expect(selectedRows()).toHaveLength(0);
    expect(rows().find((row) => row.tabIndex === 0)).toHaveAttribute("data-index", "0");
  });

  it("says how many cards there are and shows them all, or one row again", async () => {
    await search("blue");
    // jsdom has room for four cards in a row.
    expect(cardsOf("Albums")).toHaveLength(4);
    expect(cardsOf("Albums")[0]).toHaveAttribute("aria-setsize", "6");
    expect(screen.queryByRole("button", { name: /Artists|Playlists/ })).not.toBeInTheDocument();
    const more = screen.getByRole("button", { name: "Show all 6 Albums" });
    expect(more).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(more);
    await settle();
    expect(cardsOf("Albums")).toHaveLength(6);
    fireEvent.click(screen.getByRole("button", { name: "Show fewer Albums" }));
    expect(cardsOf("Albums")).toHaveLength(4);
    expect(library.search).toHaveBeenCalledOnce();
  });

  it("keeps the focus among the cards when the window gets narrower or wider", async () => {
    const observers = new Set<{ element: Element | null; run: () => void }>();
    vi.stubGlobal(
      "ResizeObserver",
      class {
        entry: { element: Element | null; run: () => void };
        constructor(run: () => void) {
          this.entry = { element: null, run };
          observers.add(this.entry);
        }
        observe(element: Element) {
          this.entry.element = element;
        }
        unobserve() {}
        disconnect() {
          observers.delete(this.entry);
        }
      },
    );
    const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get");
    const resize = async (next: number) => {
      width.mockReturnValue(next);
      act(() => observers.forEach(({ element, run }) => element?.className === "found__cards" && run()));
      await settle();
    };
    await search("blue");
    act(() => cardsOf("Albums")[3]!.focus());
    await resize(500);
    expect(cardsOf("Albums")).toHaveLength(2);
    expect(cardsOf("Albums")[1]).toHaveFocus();
    act(() => screen.getByRole("button", { name: "Show all 6 Albums" }).focus());
    await resize(2000);
    expect(cardsOf("Albums")).toHaveLength(6);
    expect(cardsOf("Albums")[5]).toHaveFocus();
    width.mockRestore();
  });

  it("does not lose the focus that is on a row the results replace", async () => {
    fireEvent.change(field(), { target: { value: "blue" } });
    act(() => rows()[2]!.focus());
    await later(PAUSE_MS);
    await settle();
    expect(heading()).toBe("Results for “blue”");
    expect(document.getElementById("main")).toHaveFocus();
  });

  it("says so when there are more cards than it can show", async () => {
    answer([], { albums: 1200 });
    await search("a");
    fireEvent.click(screen.getByRole("button", { name: "Show 500 of 1,200 Albums" }));
    await settle();
    expect(cardsOf("Albums")).toHaveLength(500);
    expect(screen.getByText("These are the best 500 of 1,200. Add a word to find the others.")).toBeInTheDocument();
  });

  it("shows cards without a track list, and nothing to play, when no track was found", async () => {
    answer([], { playlists: 1 });
    await search("mix");
    expect(screen.getByText("0 tracks")).toBeInTheDocument();
    expect(cardsOf("Playlists")).toHaveLength(1);
    expect(screen.queryByRole("grid")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Play" })).not.toBeInTheDocument();
  });

  it("plays every track found, from the start or from a row", async () => {
    await search("blue");
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await settle();
    expect(player.playList).toHaveBeenLastCalledWith({ kind: "search", query: "blue" }, null);
    fireEvent.doubleClick(rows()[2]!);
    await settle();
    expect(player.playList).toHaveBeenLastCalledWith(
      { kind: "search", query: "blue" },
      { position: 2, trackId: "t2" },
    );
  });

  it("renders only the rows near the ones in sight of 100,000 found tracks", async () => {
    const pages = vi.fn(async (_: string, limit: number, offset: number) => tracks(limit, offset));
    vi.mocked(library.search).mockResolvedValue({
      trackCount: 100_000,
      albums: { items: [], total: 0 },
      artists: { items: [], total: 0 },
      playlists: { items: [], total: 0 },
    });
    vi.mocked(library.searchTracks).mockImplementation(pages);
    const usual = rows().length;
    await search("a");
    expect(screen.getByRole("grid")).toHaveAttribute("aria-rowcount", "100001");
    expect(rows().length).toBeLessThanOrEqual(usual + 1);
    expect(document.querySelectorAll(".virtual > *").length).toBeLessThan(40);
    expect(pages).toHaveBeenCalledOnce();
  });

  describe("when there is nothing to show", () => {
    it("names the words that were not found and what to try", async () => {
      answer([]);
      await search("  blu   trane ");
      expect(heading()).toBe("Nothing found for “blu trane”");
      expect(screen.getByText("Check the spelling, or use fewer words.")).toBeInTheDocument();
    });

    it("offers the import when the library is empty", async () => {
      answer([]);
      vi.mocked(library.tracks).mockResolvedValue([]);
      await search("blue");
      expect(heading()).toBe("Your library is empty");
      expect(screen.getByRole("button", { name: "Import a folder" })).toBeInTheDocument();
    });

    it("says that the search failed and tries again", async () => {
      vi.mocked(library.search).mockRejectedValueOnce("storageFailed");
      await search("blue");
      const slow = deferred<TrackSummary[]>();
      vi.mocked(library.searchTracks).mockReturnValueOnce(slow.promise);
      expect(heading()).toBe("Results for “blue”");
      expect(screen.getByText("The search did not work.")).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Try again" }));
      await settle();
      expect(screen.getByText("Searching…")).toBeInTheDocument();
      expect(document.getElementById("main")).toHaveFocus();
      slow.resolve(tracks(2));
      await settle();
      expect(rows()).toHaveLength(2);
      expect(screen.queryByText("The search did not work.")).not.toBeInTheDocument();
    });

    it("says that the library is not available", async () => {
      vi.mocked(library.search).mockRejectedValue("libraryLocked");
      await search("blue");
      expect(screen.getByRole("main")).toHaveTextContent("The library is open in another Spotless window.");
    });
  });

  describe("the way out and back", () => {
    it.each([
      ["Escape", () => fireEvent.keyDown(field(), { key: "Escape" })],
      [
        "the clear button",
        () => {
          const clear = screen.getByRole("button", { name: "Clear the search" });
          // A click does not move the focus in jsdom.
          clear.focus();
          fireEvent.click(clear);
        },
      ],
    ])("returns to the view from before with %s, and the focus stays in the field", async (_, leave) => {
      field().focus();
      await search("blue");
      leave();
      await settle();
      expect(field()).toHaveValue("");
      expect(field()).toHaveFocus();
      expect(heading()).toBe("All tracks");
      expect(rows()[0]).toHaveTextContent("Track t1000");
    });

    it("opens a card, keeps the text, and comes back to that card with the button", async () => {
      await search("blue");
      act(() => cardsOf("Albums")[2]!.focus());
      fireEvent.click(cardsOf("Albums")[2]!);
      expect(document.getElementById("main")).toHaveFocus();
      await settle();
      expect(heading()).toBe("Album al2");
      expect(field()).toHaveValue("blue");
      expect(document.getElementById("main")).toHaveFocus();
      fireEvent.click(screen.getByRole("button", { name: "Back to the results" }));
      await settle();
      expect(heading()).toBe("Results for “blue”");
      expect(cardsOf("Albums")[2]).toHaveFocus();
      expect(cardsOf("Albums").map((card) => card.tabIndex)).toEqual([-1, -1, 0, -1]);
      expect(library.search).toHaveBeenCalledOnce();
      expect(screen.queryByRole("button", { name: "Back to the results" })).not.toBeInTheDocument();
    });

    it("comes back to the row that was left", async () => {
      await search("blue");
      fireEvent.focus(rows()[3]!);
      await settle();
      act(() => useBrowseStore.getState().open({ kind: "album", album: album("al1") }));
      await settle();
      fireEvent.click(screen.getByRole("button", { name: "Back to the results" }));
      await settle();
      expect(document.activeElement).toHaveAttribute("data-index", "3");
      expect(document.activeElement).toHaveAttribute("role", "row");
    });

    it("comes back with Enter in the field, which keeps the focus", async () => {
      await search("blue");
      fireEvent.click(cardsOf("Artists")[0]!);
      await settle();
      field().focus();
      fireEvent.submit(screen.getByRole("search"));
      await settle();
      expect(heading()).toBe("Results for “blue”");
      expect(field()).toHaveFocus();
    });

    it("offers no way back once the field was cleared", async () => {
      await search("blue");
      fireEvent.click(cardsOf("Albums")[0]!);
      await settle();
      fireEvent.click(screen.getByRole("button", { name: "Clear the search" }));
      await settle();
      expect(heading()).toBe("Album al0");
      expect(screen.queryByRole("button", { name: "Back to the results" })).not.toBeInTheDocument();
    });
  });

  describe("the keyboard", () => {
    it("goes from the field through the cards to the tracks and back up", async () => {
      await search("blue");
      field().focus();
      await press("ArrowDown");
      expect(cardsOf("Albums")[0]).toHaveFocus();
      await press("ArrowRight");
      expect(cardsOf("Albums")[1]).toHaveFocus();
      await press("ArrowDown");
      expect(cardsOf("Artists")[0]).toHaveFocus();
      await press("ArrowDown");
      await press("End");
      expect(cardsOf("Playlists")[1]).toHaveFocus();
      await press("ArrowDown");
      expect(rows()[0]).toHaveFocus();
      await press("ArrowDown");
      expect(rows()[1]).toHaveFocus();
      await press("ArrowUp");
      await press("ArrowUp");
      expect(cardsOf("Playlists")[1]).toHaveFocus();
      for (let up = 0; up < 3; up += 1) await press("ArrowUp");
      expect(field()).toHaveFocus();
    });

    it("goes to the first track when there are no cards, and from it back to the field", async () => {
      answer(tracks(3));
      await search("blue");
      field().focus();
      await press("ArrowDown");
      expect(rows()[0]).toHaveFocus();
      await press("ArrowUp");
      expect(field()).toHaveFocus();
    });

    it("does not wait for the pause when the arrow key asks for the results", async () => {
      field().focus();
      fireEvent.change(field(), { target: { value: "blue" } });
      await press("ArrowDown");
      expect(heading()).toBe("Results for “blue”");
      expect(cardsOf("Albums")[0]).toHaveFocus();
    });

    it("leaves the keys to an input method that composes a character", async () => {
      await search("blue");
      field().focus();
      await press("Escape", { isComposing: true });
      await press("ArrowDown", { isComposing: true });
      expect(field()).toHaveValue("blue");
      expect(field()).toHaveFocus();
    });

    it("opens a card with Enter and with Space", async () => {
      await search("blue");
      for (const [key, name] of [["Enter", "Album al1"], [" ", "Album al1"]] as const) {
        act(() => cardsOf("Albums")[1]!.focus());
        await press(key);
        expect(heading()).toBe(name);
        fireEvent.submit(screen.getByRole("search"));
        await settle();
      }
    });
  });

  it("reads out the numbers once the results rest, and not again for the same ones", async () => {
    const said = () => screen.getAllByRole("status").map((region) => region.textContent).join("");
    await search("bl");
    await search("blue");
    expect(said()).toBe("");
    await later(1000);
    expect(said()).toBe("Found: 40 tracks, 6 albums, 1 artist, 2 playlists");
    const announce = vi.spyOn(useNoticeStore.getState(), "announce");
    await change(() => refreshLibrary());
    await later(1000);
    expect(announce).not.toHaveBeenCalled();
  });

  describe("after a change of the library", () => {
    it("reads the results again in place, with the focus where it was", async () => {
      await search("blue");
      const card = cardsOf("Artists")[0]!;
      act(() => card.focus());
      answer([track("t0"), track("added"), ...tracks(39, 1)], { albums: 6, artists: 2, playlists: 2 });
      await change(() => refreshLibrary());
      expect(screen.getByText("41 tracks")).toBeInTheDocument();
      expect(rows()[1]).toHaveTextContent("Track added");
      expect(cardsOf("Artists")).toHaveLength(2);
      expect(cardsOf("Artists")[0]).toBe(card);
      expect(card).toHaveFocus();
    });

    it("moves the focus to the page when the last card goes and no other takes its place", async () => {
      vi.mocked(playlists.delete).mockResolvedValue(null);
      await search("blue");
      act(() => cardsOf("Playlists")[1]!.focus());
      answer(tracks(40), { albums: 6, artists: 1 });
      await change(() => deletePlaylist("pl1"));
      expect(document.getElementById("main")).toHaveFocus();
    });

    it("drops the card of a playlist that was deleted, and the focus goes to the one next to it", async () => {
      vi.mocked(playlists.delete).mockResolvedValue(null);
      await search("blue");
      act(() => cardsOf("Playlists")[1]!.focus());
      answer(tracks(40), { albums: 6, artists: 1, playlists: 1 });
      await change(() => deletePlaylist("pl1"));
      expect(names(cardsOf("Playlists"))).toEqual(["Playlist pl0, Playlist"]);
      expect(cardsOf("Playlists")[0]).toHaveFocus();
      expect(heading()).toBe("Results for “blue”");
    });

    it("keeps the results and offers to try again when they cannot be read", async () => {
      await search("blue");
      vi.mocked(library.search).mockRejectedValueOnce("storageFailed");
      await change(() => refreshLibrary());
      expect(cardsOf("Albums")).toHaveLength(4);
      expect(screen.getByRole("main")).toHaveTextContent("Some results could not be loaded");
      fireEvent.click(screen.getByRole("button", { name: "Try again" }));
      await settle();
      expect(screen.queryByRole("button", { name: "Try again" })).not.toBeInTheDocument();
    });
  });

  it("asks before it deletes a playlist from its card", async () => {
    await search("blue");
    act(() => cardsOf("Playlists")[0]!.focus());
    await press("Delete");
    expect(usePlaylistDialogs.getState().dialog).toMatchObject({ kind: "delete", from: "results" });
  });

  it("goes on to the next card when the playlist of one was deleted from the results", async () => {
    vi.mocked(playlists.delete).mockResolvedValue(null);
    answer(tracks(40), { playlists: 3 });
    await search("blue");
    const [first, second] = cardsOf("Playlists");
    act(() => first!.focus());
    await press("Delete");
    // The modal dialog of a browser gives the focus back when it closes; the one of jsdom does not.
    const close = vi.spyOn(HTMLDialogElement.prototype, "close").mockImplementation(function (this: HTMLDialogElement) {
      this.removeAttribute("open");
      first!.focus();
    });
    const found = vi.mocked(library.search).getMockImplementation()!;
    vi.mocked(library.search).mockImplementation(async (query, limit) => {
      const all = await found(query, limit);
      return { ...all, playlists: { items: all.playlists.items.slice(1), total: 2 } };
    });
    fireEvent.click(screen.getByRole("button", { name: "Delete playlist" }));
    await settle();
    expect(names(cardsOf("Playlists"))).toEqual(["Playlist pl1, Playlist", "Playlist pl2, Playlist"]);
    expect(second).toHaveFocus();
    close.mockRestore();
  });

  it("does not empty the track list between two results", async () => {
    await search("blue");
    const lengths: number[] = [];
    const stop = useTrackList.subscribe((list) => lengths.push(list.items.length));
    await search("blues");
    stop();
    expect(lengths.length).toBeGreaterThan(0);
    expect(lengths).not.toContain(0);
  });
});
