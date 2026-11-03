// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { library } from "../../ipc/library";
import { MAX_QUEUE, player } from "../../ipc/player";
import { useBrowseStore, useTrackList } from "../../state/browse";
import { useImportStore } from "../../state/import";
import { usePlayerStore } from "../../state/player";
import { album, artist, pagesOf, settle, track, tracks } from "../../test-fixtures";
import { listRows, playFrom, TrackList } from "./TrackList";

vi.mock("../../ipc/player", () => ({
  MAX_QUEUE: 100_000,
  player: { playTracks: vi.fn(), playNext: vi.fn(), enqueue: vi.fn(), toggle: vi.fn() },
}));
vi.mock("../../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn() },
}));

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

/** Opens a view whose tracks come from `items`, as the backend would page them. */
async function showView(items: ReturnType<typeof tracks>, view = { kind: "all" } as const) {
  const source = pagesOf(items);
  vi.mocked(library.tracks).mockImplementation(source);
  vi.mocked(library.albumTracks).mockImplementation((_, limit, offset) => source(limit, offset));
  vi.mocked(library.artistTracks).mockImplementation((_, limit, offset) => source(limit, offset));
  act(() => useBrowseStore.getState().open(view));
  await flush();
  return source;
}

function trackRows() {
  return screen.getAllByRole("row").filter((row) => row.getAttribute("aria-rowindex") !== "1");
}

describe("TrackList", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLocaleStore.setState({ locale: "en" });
    usePlayerStore.setState({ state: null, queue: null });
    useImportStore.setState({ visible: false, phase: { step: "intro" }, error: null });
    for (const command of [player.playTracks, player.playNext, player.enqueue, player.toggle]) {
      vi.mocked(command).mockResolvedValue(undefined);
    }
  });

  it("says that the library is loading", () => {
    vi.mocked(library.tracks).mockReturnValue(new Promise(() => {}));
    useBrowseStore.getState().open({ kind: "all" });
    render(<TrackList />);
    expect(screen.getByRole("status")).toHaveTextContent("Loading the library…");
  });

  it("explains why the library cannot be opened", async () => {
    for (const [code, text] of [
      ["libraryUnavailable", "The library could not be opened."],
      ["libraryLocked", "open in another Spotless window"],
      ["libraryTooNew", "newer version of Spotless"],
    ]) {
      vi.mocked(library.tracks).mockRejectedValue(code);
      useBrowseStore.getState().open({ kind: "all" });
      const { unmount } = render(<TrackList />);
      await flush();
      expect(screen.getByRole("alert")).toHaveTextContent(text!);
      unmount();
    }
  });

  it("offers to try again when the tracks could not be loaded", async () => {
    vi.mocked(library.tracks).mockRejectedValueOnce("storageFailed");
    useBrowseStore.getState().open({ kind: "all" });
    render(<TrackList />);
    await flush();
    expect(screen.getByRole("alert")).toHaveTextContent("The tracks could not be loaded.");
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(2)));
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await flush();
    expect(trackRows()).toHaveLength(2);
  });

  it("points an empty library to the import", async () => {
    await showView([]);
    render(<TrackList />);
    expect(screen.getByRole("heading", { name: "Your library is empty" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Import a folder" }));
    expect(useImportStore.getState().visible).toBe(true);
  });

  it("renders only a window of a long list and asks for more near its end", async () => {
    const all = tracks(50_000);
    const source = await showView(all);
    render(<TrackList />);
    const grid = screen.getByRole("grid", { name: "All tracks" });
    expect(grid).toHaveAttribute("aria-rowcount", "-1");
    const shown = trackRows().length;
    expect(shown).toBeGreaterThan(5);
    expect(shown).toBeLessThan(60);
    expect(source).toHaveBeenCalledTimes(1);

    const scroller = grid.querySelector<HTMLElement>(".tracks__scroller")!;
    await act(async () => {
      scroller.scrollTop = 500 * 56 - 700;
      scroller.dispatchEvent(new Event("scroll"));
    });
    await flush();
    expect(source).toHaveBeenLastCalledWith(500, 500);
    expect(useTrackList.getState().items).toHaveLength(1000);
    expect(trackRows().length).toBeLessThan(60);

    act(() => useTrackList.setState({ items: all, complete: true }));
    expect(grid).toHaveAttribute("aria-rowcount", "50001");
    expect(trackRows().length).toBeLessThan(60);
  });

  it("plays the loaded list from the chosen track", async () => {
    await showView(tracks(3));
    render(<TrackList />);
    fireEvent.click(screen.getByRole("button", { name: "Play Track t1" }));
    expect(player.playTracks).toHaveBeenCalledWith(["t0", "t1", "t2"], 1);
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(player.playTracks).toHaveBeenLastCalledWith(["t0", "t1", "t2"], 0);
  });

  it("cuts a list longer than the queue to a window that starts at the chosen track", () => {
    const all = tracks(MAX_QUEUE + 10);
    void playFrom(all, MAX_QUEUE + 5);
    const [ids, start] = vi.mocked(player.playTracks).mock.calls[0]!;
    expect(ids).toHaveLength(MAX_QUEUE);
    expect(ids[start]).toBe(`t${MAX_QUEUE + 5}`);
  });

  it("moves through the rows with the keyboard and plays with Enter", async () => {
    await showView(tracks(30));
    render(<TrackList />);
    const rows = trackRows();
    expect(rows[0]).toHaveAttribute("tabindex", "0");
    expect(rows[1]).toHaveAttribute("tabindex", "-1");
    act(() => rows[0]!.focus());
    fireEvent.keyDown(rows[0]!, { key: "ArrowDown" });
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Track t2");
    fireEvent.keyDown(document.activeElement!, { key: "End" });
    expect(document.activeElement).toHaveTextContent("Track t29");
    fireEvent.keyDown(document.activeElement!, { key: "Home" });
    expect(document.activeElement).toHaveTextContent("Track t0");
    fireEvent.keyDown(document.activeElement!, { key: "Enter" });
    expect(player.playTracks).toHaveBeenCalledWith(expect.any(Array), 0);
    await settle();
  });

  it("starts every view at its first row", async () => {
    await showView(tracks(30));
    render(<TrackList />);
    act(() => trackRows()[0]!.focus());
    fireEvent.keyDown(document.activeElement!, { key: "End" });
    expect(trackRows().find((row) => row.tabIndex === 0)).toHaveTextContent("Track t29");
    await showView(tracks(30), { kind: "artist", artist: artist("ar1") } as never);
    expect(trackRows()[0]).toHaveAttribute("tabindex", "0");
    expect(trackRows().filter((row) => row.tabIndex === 0)).toHaveLength(1);
    await settle();
  });

  it("opens the track menu from the keyboard and returns the focus to the row", async () => {
    await showView([track("a", { albumId: "al1", album: "Album" }), track("b")]);
    render(<TrackList />);
    const row = trackRows()[0]!;
    act(() => row.focus());
    fireEvent.keyDown(row, { key: "F10", shiftKey: true });
    const menu = screen.getByRole("menu", { name: "Actions for Track a" });
    expect(within(menu).getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
      "Play",
      "Play next",
      "Add to queue",
      "Go to album",
      "Track details",
    ]);
    expect(document.activeElement).toHaveTextContent("Play");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Play next" }));
    expect(player.playNext).toHaveBeenCalledWith(["a"]);
    expect(document.activeElement).toBe(row);

    fireEvent.contextMenu(row, { clientX: 10, clientY: 10 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Add to queue" }));
    expect(player.enqueue).toHaveBeenCalledWith(["a"]);

    fireEvent.keyDown(row, { key: "ContextMenu" });
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(document.activeElement).toBe(row);
    await settle();
  });

  it("shows the real format of a track in its details", async () => {
    await showView([track("a", { codec: "mp3", lossless: false, bitrateKbps: 192, container: "mp3" })]);
    render(<TrackList />);
    fireEvent.contextMenu(trackRows()[0]!);
    fireEvent.click(screen.getByRole("menuitem", { name: "Track details" }));
    const dialog = screen.getByRole("dialog", { name: "Track details" });
    expect(dialog).toHaveTextContent("MP3 192 kbps 44.1 kHz");
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("opens the album of a track from its menu", async () => {
    await showView([track("a", { albumId: "al1", album: "Album one" })]);
    render(<TrackList />);
    fireEvent.contextMenu(trackRows()[0]!);
    fireEvent.click(screen.getByRole("menuitem", { name: "Go to album" }));
    expect(useBrowseStore.getState().view).toMatchObject({ kind: "album", album: { id: "al1", title: "Album one" } });
    await settle();
  });

  it("numbers album tracks by their tags and heads each disc", async () => {
    const items = [
      track("a", { albumId: "al1", discNumber: 1, trackNumber: 1 }),
      track("b", { albumId: "al1", discNumber: 1, trackNumber: 2 }),
      track("c", { albumId: "al1", discNumber: 2, trackNumber: 1 }),
    ];
    await showView(items, { kind: "album", album: album("al1", { title: "Two discs", trackCount: 3 }) } as never);
    render(<TrackList />);
    expect(screen.getByRole("heading", { name: "Two discs" })).toBeInTheDocument();
    expect(screen.getByText("Artist • 2001 • 3 tracks")).toBeInTheDocument();
    expect(screen.getAllByRole("rowheader").map((cell) => cell.textContent)).toEqual(["Disc 1", "Disc 2"]);
    const numbers = trackRows()
      .filter((row) => row.getAttribute("tabindex") !== null)
      .map((row) => row.querySelector(".tracks__number")?.textContent);
    expect(numbers).toEqual(["1", "2", "1"]);
  });

  it("keeps room for the tracks of an artist that are not loaded yet", async () => {
    vi.mocked(library.artistTracks).mockResolvedValue(tracks(500));
    useBrowseStore.getState().open({ kind: "artist", artist: artist("ar1", { name: "Somebody", trackCount: 900 }) });
    render(<TrackList />);
    await flush();
    expect(screen.getByRole("heading", { name: "Somebody" })).toBeInTheDocument();
    expect(screen.getByRole("grid")).toHaveAttribute("aria-rowcount", "901");
    expect(listRows(useBrowseStore.getState().view, useTrackList.getState().items, false)).toHaveLength(900);
  });

  it("marks the track that plays", async () => {
    await showView(tracks(2));
    usePlayerStore.setState({
      state: {
        status: "playing",
        current: { entryId: 1, trackId: "t1" },
        durationMs: 1,
        volume: 1,
        repeat: "off",
        shuffle: false,
        error: null,
      },
    });
    render(<TrackList />);
    const current = trackRows()[1]!;
    expect(current).toHaveAttribute("aria-current", "true");
    expect(current).toHaveTextContent("Now playing");
    fireEvent.click(within(current).getByRole("button", { name: "Pause" }));
    expect(player.toggle).toHaveBeenCalledOnce();
  });

  it("renders titles as text, never as markup", async () => {
    await showView([track("a", { title: "<img src=x onerror=alert(1)>" })]);
    const { container } = render(<TrackList />);
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
  });

  it("translates the list", async () => {
    useLocaleStore.setState({ locale: "ru" });
    await showView(tracks(2));
    render(<TrackList />);
    expect(screen.getByRole("grid", { name: "Все треки" })).toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: "Длительность" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Воспроизвести Track t0" })).toBeInTheDocument();
  });
});
