// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { OpenView } from "../../app/OpenView";
import { useLocaleStore } from "../../i18n";
import { library } from "../../ipc/library";
import { player } from "../../ipc/player";
import { useBrowseStore } from "../../state/browse";
import { useAlbums, useLibraryStore } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { useQueueSource } from "../../state/playing";
import { album, pagesOf, settle, track } from "../../test-fixtures";
import { observedWidth } from "../../test-resize";

vi.mock("../../ipc/player", () => ({ MAX_QUEUE: 100_000, player: { playList: vi.fn(), toggle: vi.fn() } }));
vi.mock("../../ipc/library", () => ({
  MAX_PAGE: 500,
  MAX_QUERY: 200,
  library: { tracks: vi.fn(), albums: vi.fn(), albumTracks: vi.fn() },
}));

/** The test window is 1024 px wide, which holds five tiles. */
const COLUMNS = 5;
const albums = (count: number) => Array.from({ length: count }, (_, index) => album(`al${index}`));
const list = () => screen.getByRole("list", { name: "Albums" });
const tile = (index: number) => document.querySelector<HTMLElement>(`#album-wall button[data-index="${index}"]`);
const shown = () => within(list()).getAllByRole("listitem").length;
const press = (key: string) => fireEvent.keyDown(document.activeElement!, { key });
const focused = () => document.activeElement!.getAttribute("data-index");

async function showWall(count: number) {
  const source = pagesOf(albums(count));
  vi.mocked(library.albums).mockImplementation(source);
  act(() => useBrowseStore.getState().open({ kind: "albums" }));
  render(
    <main id="main" tabIndex={-1}>
      <OpenView />
    </main>,
  );
  await act(() => useAlbums.getState().open(library.albums));
  return source;
}

beforeEach(() => {
  vi.clearAllMocks();
  useLocaleStore.setState({ locale: "en" });
  usePlayerStore.setState({ state: null, queue: null });
  useAlbums.setState({ items: [], complete: false, error: null });
  useQueueSource.setState({ key: null });
  vi.mocked(player.playList).mockResolvedValue(undefined);
  vi.mocked(player.toggle).mockResolvedValue(undefined);
  vi.mocked(library.albumTracks).mockResolvedValue([track("a")]);
});

describe("AlbumWall", () => {
  it("names every album, its artist and its year, and counts them", async () => {
    await showWall(3);
    expect(screen.getByRole("heading", { name: "Albums" })).toBeInTheDocument();
    expect(screen.getByText("3 albums")).toBeInTheDocument();
    const items = within(list()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[1]).toHaveAttribute("aria-posinset", "2");
    expect(items[1]).toHaveAttribute("aria-setsize", "3");
    expect(tile(1)).toHaveAccessibleName("Album al1, Artist, 2001");
    expect(list()).toHaveAccessibleDescription(/arrow keys/);
  });

  it("renders only the rows near the ones in sight and asks for more near the end", async () => {
    const source = await showWall(1200);
    expect(shown()).toBeGreaterThan(2 * COLUMNS);
    expect(shown()).toBeLessThan(12 * COLUMNS);
    expect(source).toHaveBeenCalledTimes(1);
    const scroller = document.querySelector(".view__scroller")!;
    await act(async () => {
      scroller.scrollTop = scroller.querySelector("ul")!.style.height ? 1_000_000 : 0;
      scroller.dispatchEvent(new Event("scroll"));
    });
    await settle();
    expect(source).toHaveBeenLastCalledWith(500, 500);
    expect(shown()).toBeLessThan(12 * COLUMNS);
  });

  it("has one tab stop, which the arrow keys move in both directions", async () => {
    await showWall(23);
    expect(within(list()).getAllByRole("button").filter((button) => button.tabIndex === 0)).toEqual([tile(0)]);
    act(() => tile(0)!.focus());
    press("ArrowRight");
    press("ArrowDown");
    expect(focused()).toBe(String(COLUMNS + 1));
    press("ArrowLeft");
    press("ArrowUp");
    expect(focused()).toBe("0");
    press("End");
    await settle();
    expect(focused()).toBe("22");
    expect(within(list()).getAllByRole("button").filter((button) => button.tabIndex === 0)).toEqual([tile(22)]);
    press("Home");
    await settle();
    expect(focused()).toBe("0");
  });

  it("keeps the album at the top there when the width changes, also on the way back", async () => {
    const { resize, restore } = observedWidth();
    resize("*", 1024);
    await showWall(400);
    const scroller = document.querySelector(".view__scroller")!;
    const heightOfRow = () => parseFloat(list().style.height) / Math.ceil(400 / inRow());
    const inRow = () => new Set([...list().querySelectorAll<HTMLElement>("li")].map((item) => item.style.getPropertyValue("--column"))).size;
    const atTop = () => {
      const row = scroller.scrollTop / heightOfRow();
      return { index: Math.floor(row + 0.001) * inRow(), within: row % 1 };
    };
    act(() => {
      scroller.scrollTop = 30.5 * heightOfRow();
      fireEvent.scroll(scroller);
    });
    expect(inRow()).toBe(5);
    expect(atTop()).toEqual({ index: 150, within: expect.closeTo(0.5) as number });
    for (const [width, columns, index] of [
      [860, 4, 148],
      [1230, 6, 150],
      [500, 3, 150],
      [860, 4, 148],
      [1024, 5, 150],
    ] as const) {
      resize("#album-wall", width);
      expect(inRow()).toBe(columns);
      expect(atTop()).toEqual({ index, within: expect.closeTo(0.5) as number });
      expect(tile(index)).toBeInTheDocument();
      // The browser tells about the new place afterwards.
      fireEvent.scroll(scroller);
    }
    restore();
  });

  it("opens an album and comes back to it", async () => {
    await showWall(40);
    act(() => tile(0)!.focus());
    press("ArrowDown");
    fireEvent.click(document.activeElement!);
    expect(screen.getByRole("main")).toHaveFocus();
    await settle();
    expect(screen.getByRole("heading", { name: `Album al${COLUMNS}` })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Back to the albums" }));
    await settle();
    expect(focused()).toBe(String(COLUMNS));
  });

  it("offers no way back to an album that was opened from elsewhere", async () => {
    await showWall(2);
    act(() => useBrowseStore.getState().open({ kind: "album", album: album("al1") }));
    await settle();
    expect(screen.queryByRole("button", { name: "Back to the albums" })).not.toBeInTheDocument();
  });

  it("plays an album without opening it, and pauses the one that plays", async () => {
    await showWall(3);
    fireEvent.click(screen.getByRole("button", { name: "Play Album al1" }));
    await settle();
    expect(player.playList).toHaveBeenCalledExactlyOnceWith({ kind: "album", id: "al1" }, null);
    expect(useBrowseStore.getState().view.kind).toBe("albums");

    act(() => {
      useLibraryStore.getState().remember([track("a", { albumId: "al1" })]);
      useQueueSource.setState({ key: "album:al1" });
      usePlayerStore.setState({
        state: {
          status: "playing",
          current: { entryId: 1, trackId: "a" },
          durationMs: 1,
          volume: 1,
          repeat: "off",
          shuffle: false,
          error: null,
        },
      });
    });
    expect(tile(1)).toHaveAccessibleName("Now playing: Album al1, Artist, 2001");
    fireEvent.click(within(list()).getByRole("button", { name: "Pause" }));
    expect(player.toggle).toHaveBeenCalledOnce();
  });

  it("starts the album again when its track plays from another list", async () => {
    await showWall(3);
    act(() => {
      useLibraryStore.getState().remember([track("a", { albumId: "al1" })]);
      useQueueSource.setState({ key: "playlist:pl1" });
      usePlayerStore.setState({
        state: {
          status: "playing",
          current: { entryId: 1, trackId: "a" },
          durationMs: 1,
          volume: 1,
          repeat: "off",
          shuffle: false,
          error: null,
        },
      });
    });
    expect(tile(1)).toHaveAccessibleName("Now playing: Album al1, Artist, 2001");
    expect(within(list()).queryByRole("button", { name: "Pause" })).not.toBeInTheDocument();
    await act(async () => fireEvent.click(within(list()).getByRole("button", { name: "Play Album al1" })));
    expect(player.toggle).not.toHaveBeenCalled();
    expect(player.playList).toHaveBeenCalledWith({ kind: "album", id: "al1" }, null);
  });

  it("says that it loads, and offers to try again when it could not", async () => {
    vi.mocked(library.albums).mockRejectedValueOnce("storageFailed");
    act(() => useBrowseStore.getState().open({ kind: "albums" }));
    render(<OpenView />);
    expect(screen.getByRole("status")).toHaveTextContent("Loading the library…");
    await act(() => useAlbums.getState().open(library.albums));
    vi.mocked(library.albums).mockImplementation(pagesOf(albums(2)));
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await settle();
    expect(shown()).toBe(2);
  });
});
