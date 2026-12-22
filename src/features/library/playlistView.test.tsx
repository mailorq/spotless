// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { library } from "../../ipc/library";
import { player } from "../../ipc/player";
import { type PlaylistEntry, playlists } from "../../ipc/playlists";
import { useBrowseStore, useTrackList } from "../../state/browse";
import { usePlaylists } from "../../state/library";
import { useNoticeStore } from "../../state/notices";
import { usePlayerStore } from "../../state/player";
import { useSelectionStore } from "../../state/selection";
import { deferred, entries, pagesOf, playlist, settle, track, tracks } from "../../test-fixtures";
import { TrackList } from "./TrackList";

vi.mock("../../ipc/player", () => ({
  MAX_QUEUE: 100_000,
  player: { playList: vi.fn(), playTracks: vi.fn(), playNext: vi.fn(), enqueue: vi.fn(), toggle: vi.fn() },
}));
vi.mock("../../ipc/library", () => ({ MAX_PAGE: 500, library: { tracks: vi.fn() }, listenToLibrary: vi.fn() }));
vi.mock("../../ipc/playlists", () => ({
  playlists: { list: vi.fn(), tracks: vi.fn(), remove: vi.fn(), move: vi.fn() },
}));

/** What the backend holds of the open playlist. */
let stored: PlaylistEntry[];

const letters = (text: string) => entries([...text].map((id) => track(id)));
const shown = () => useTrackList.getState().items.map((row) => row.track.id).join("");
const heard = () => useNoticeStore.getState().announcement?.text;
const title = (row: Element | null) => row?.querySelector(".tracks__title")?.textContent?.replace("Track ", "");
const rows = () => screen.getAllByRole("row").filter((row) => row.hasAttribute("data-index"));
/** The rows from top to bottom, whatever their order in the document. */
const onScreen = () =>
  rows()
    .sort((a, b) => Number(a.dataset.index) - Number(b.dataset.index))
    .map(title)
    .join("");
const rowAt = (index: number) => rows().find((row) => row.dataset.index === String(index))!;
const press = (key: string, options: KeyboardEventInit = {}) =>
  fireEvent.keyDown(document.activeElement!, { key, ...options });

async function showPlaylist(items: PlaylistEntry[], name = "Road") {
  stored = items;
  const card = playlist("pl1", { name, trackCount: items.length });
  vi.mocked(playlists.list).mockImplementation(pagesOf([card]));
  await usePlaylists.getState().open(playlists.list);
  act(() => useBrowseStore.getState().open({ kind: "playlist", playlist: card }));
  render(
    <main id="main" tabIndex={-1}>
      <TrackList />
    </main>,
  );
  await settle();
}

beforeEach(() => {
  vi.resetAllMocks();
  usePlayerStore.setState({ state: null, queue: null });
  useNoticeStore.setState({ notice: null, announcement: null });
  vi.mocked(player.playList).mockResolvedValue(undefined);
  vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(2)));
  vi.mocked(playlists.tracks).mockImplementation(async (_, limit, offset) => stored.slice(offset, offset + limit));
  vi.mocked(playlists.remove).mockImplementation(async (_, items) => {
    stored = stored.filter((entry) => !items.includes(entry.item));
    return null;
  });
  vi.mocked(playlists.move).mockResolvedValue(null);
});
afterEach(settle);

describe("the view of a playlist", () => {
  it("shows its name, its count and the places of its tracks, a track that is in it twice included", async () => {
    window.matchMedia = vi.fn((media: string) => ({
      matches: true,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })) as unknown as typeof window.matchMedia;
    try {
      await showPlaylist(letters("aba"));
      expect(screen.getByRole("heading", { level: 2, name: "Road" })).toBeInTheDocument();
      expect(screen.getByText("Playlist")).toBeInTheDocument();
      expect(screen.getByText("3 tracks")).toBeInTheDocument();
      expect(rows().map((row) => row.querySelector(".tracks__number")?.textContent)).toEqual(["1", "2", "3"]);
      expect(onScreen()).toBe("aba");
      fireEvent.click(rowAt(2));
      expect(screen.getAllByRole("row", { selected: true })).toEqual([rowAt(2)]);
      fireEvent.doubleClick(rowAt(2));
      expect(player.playList).toHaveBeenCalledWith({ kind: "playlist", id: "pl1" }, { position: 2, trackId: "a" });
    } finally {
      Reflect.deleteProperty(window, "matchMedia");
    }
  });

  it("says how tracks get into an empty one and leads to them", async () => {
    await showPlaylist([]);
    expect(screen.getByRole("heading", { level: 3, name: "This playlist is empty" })).toBeInTheDocument();
    expect(screen.getByText(/choose “Add to playlist…”/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Play" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "More actions for Road" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show all tracks" }));
    expect(useBrowseStore.getState().view).toEqual({ kind: "all" });
  });

  it("describes its keys, which other views do not have", async () => {
    await showPlaylist(letters("ab"));
    expect(screen.getByRole("grid")).toHaveAccessibleDescription(/Delete takes them out/);
    act(() => useBrowseStore.getState().open({ kind: "all" }));
    await settle();
    expect(screen.getByRole("grid")).not.toHaveAccessibleDescription(/Delete takes them out/);
    act(() => rowAt(0).focus());
    press("Delete");
    press("ArrowDown", { altKey: true });
    expect(playlists.remove).not.toHaveBeenCalled();
    expect(playlists.move).not.toHaveBeenCalled();
    fireEvent.contextMenu(rowAt(0));
    expect(screen.queryByRole("menuitem", { name: "Remove from this playlist" })).not.toBeInTheDocument();
  });
});

describe("removing from a playlist", () => {
  it("removes the focused row with Delete and focuses the one that takes its place", async () => {
    await showPlaylist(letters("abcd"));
    act(() => rowAt(1).focus());
    press("Delete");
    expect(onScreen()).toBe("acd");
    expect(title(document.activeElement)).toBe("c");
    expect(screen.getByText("3 tracks")).toBeInTheDocument();
    expect(heard()).toBe("Removed 1 track");
    press("Delete", { repeat: true });
    expect(onScreen()).toBe("acd");
    press("Delete");
    press("Delete");
    expect(title(document.activeElement)).toBe("a");
    await settle();
    expect(vi.mocked(playlists.remove).mock.calls).toEqual([
      ["pl1", [2]],
      ["pl1", [3]],
      ["pl1", [4]],
    ]);
  });

  it("removes the selection from its menu, one copy of a track without the other", async () => {
    await showPlaylist(letters("abcab"));
    fireEvent.click(rowAt(3));
    fireEvent.click(rowAt(1), { ctrlKey: true });
    fireEvent.contextMenu(rowAt(3));
    const menu = screen.getByRole("menu", { name: "Actions for 2 tracks" });
    expect(within(menu).getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
      "Play",
      "Play next",
      "Add to queue",
      "Add to playlist…",
      "Remove from this playlist",
    ]);
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Remove from this playlist" }));
    expect(onScreen()).toBe("acb");
    expect(title(document.activeElement)).toBe("c");
    expect(screen.queryAllByRole("row", { selected: true })).toHaveLength(0);
    await settle();
    expect(playlists.remove).toHaveBeenCalledWith("pl1", [2, 4]);
  });

  it("moves the focus to the page when the last rows go", async () => {
    await showPlaylist(letters("ab"));
    act(() => rowAt(0).focus());
    press("a", { ctrlKey: true });
    press("Delete");
    expect(screen.getByRole("heading", { name: "This playlist is empty" })).toBeInTheDocument();
    expect(document.activeElement).toBe(document.getElementById("main"));
    expect(heard()).toBe("Removed 2 tracks");
  });

  it("loads the rows that follow when all the loaded ones go", async () => {
    await showPlaylist(entries(tracks(620)));
    expect(useTrackList.getState().items).toHaveLength(500);
    act(() => rowAt(0).focus());
    press("End", { shiftKey: true });
    press("Delete");
    await settle();
    expect(useTrackList.getState().items.map((row) => row.item)).toEqual(stored.map((entry) => entry.item));
    expect(stored).toHaveLength(120);
    expect(rowAt(0)).toHaveTextContent("Track t500");
  });

  it("removes nothing while every row is still being selected", async () => {
    await showPlaylist(entries(tracks(620)));
    const page = deferred<PlaylistEntry[]>();
    vi.mocked(playlists.tracks).mockReturnValueOnce(page.promise);
    act(() => rowAt(0).focus());
    press("a", { ctrlKey: true });
    press("Delete");
    expect(playlists.remove).not.toHaveBeenCalled();
    page.resolve(stored.slice(500));
    await settle();
    press("Delete");
    await settle();
    expect(vi.mocked(playlists.remove).mock.calls[0]?.[1]).toHaveLength(620);
  });
});

describe("a refused change", () => {
  const focused = () => title(document.activeElement);

  it("leaves the keys on the row that has the focus when a removed one comes back above it", async () => {
    await showPlaylist(letters("abcd"));
    act(() => rowAt(0).focus());
    vi.mocked(playlists.remove).mockRejectedValueOnce("storageFailed");
    press("Delete");
    await settle();
    expect(onScreen()).toBe("abcd");
    expect(focused()).toBe("b");
    expect(rowAt(1)).toHaveAttribute("tabindex", "0");
    press("Delete");
    await settle();
    expect(shown()).toBe("acd");
  });

  it("leaves the keys on the row that has the focus when its move is taken back", async () => {
    await showPlaylist(letters("abcd"));
    act(() => rowAt(1).focus());
    vi.mocked(playlists.move).mockRejectedValueOnce("storageFailed");
    press("ArrowDown", { altKey: true });
    await settle();
    expect(onScreen()).toBe("abcd");
    expect(focused()).toBe("b");
    press("Delete");
    await settle();
    expect(shown()).toBe("acd");
  });
});

describe("the menu while every row is being selected", () => {
  it("acts on the rows that are selected so far and ends the wait for the rest", async () => {
    await showPlaylist(entries(tracks(620)));
    const page = deferred<PlaylistEntry[]>();
    vi.mocked(playlists.tracks).mockReturnValueOnce(page.promise);
    fireEvent.click(rowAt(0));
    fireEvent.click(rowAt(1), { ctrlKey: true });
    act(() => rowAt(1).focus());
    press("a", { ctrlKey: true });
    fireEvent.contextMenu(rowAt(1));
    expect(screen.getByRole("menu")).toHaveTextContent("2 tracks selected");
    page.resolve(stored.slice(500));
    await settle();
    expect(useSelectionStore.getState().ids.size).toBe(2);
    fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitem", { name: /Remove/ }));
    await settle();
    expect(vi.mocked(playlists.remove).mock.calls[0]?.[1]).toHaveLength(2);
  });
});

describe("a playlist that could not be loaded again", () => {
  it("offers to try again instead of calling it empty", async () => {
    await showPlaylist(letters("ab"));
    act(() => rowAt(0).focus());
    press("a", { ctrlKey: true });
    vi.mocked(playlists.remove).mockRejectedValueOnce("storageFailed");
    vi.mocked(playlists.tracks).mockRejectedValueOnce("storageFailed");
    press("Delete");
    await settle();
    expect(screen.queryByText("This playlist is empty")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await settle();
    expect(onScreen()).toBe("ab");
  });
});

describe("moving with the keyboard", () => {
  it("moves the focused row by one, keeps the focus on it and tells its place", async () => {
    await showPlaylist(letters("abcd"));
    act(() => rowAt(1).focus());
    press("ArrowDown", { altKey: true });
    expect(onScreen()).toBe("acbd");
    expect(title(document.activeElement)).toBe("b");
    expect(heard()).toBe("Moved to position 3 of 4");
    press("ArrowDown", { altKey: true });
    expect(onScreen()).toBe("acdb");
    press("ArrowDown", { altKey: true });
    expect(heard()).toBe("Already at the end");
    press("ArrowUp", { altKey: true });
    expect(onScreen()).toBe("acbd");
    expect(rowAt(2)).toHaveAttribute("tabindex", "0");
    expect(document.activeElement).toBe(rowAt(2));
    await settle();
    expect(playlists.move).toHaveBeenLastCalledWith("pl1", [2], 4);
  });

  it("moves a selected block, brought together, and keeps it selected", async () => {
    await showPlaylist(letters("abcdef"));
    fireEvent.click(rowAt(2));
    fireEvent.click(rowAt(4), { ctrlKey: true });
    act(() => rowAt(4).focus());
    press("ArrowUp", { altKey: true });
    expect(onScreen()).toBe("acebdf");
    expect(title(document.activeElement)).toBe("e");
    expect(heard()).toBe("Moved 2 tracks to position 2 of 6");
    expect(screen.getAllByRole("row", { selected: true }).map(title)).toEqual(["c", "e"]);
    press("ArrowUp", { altKey: true });
    press("ArrowUp", { altKey: true });
    expect(onScreen()).toBe("ceabdf");
    expect(heard()).toBe("Already at the start");
    await settle();
    expect(playlists.move).toHaveBeenLastCalledWith("pl1", [3, 5], 1);
  });

  it("puts the rows back where they were when the move fails", async () => {
    await showPlaylist(letters("abc"));
    vi.mocked(playlists.move).mockRejectedValueOnce("storageFailed");
    act(() => rowAt(0).focus());
    press("ArrowDown", { altKey: true });
    expect(onScreen()).toBe("bac");
    await settle();
    expect(onScreen()).toBe("abc");
    expect(shown()).toBe("abc");
    expect(useNoticeStore.getState().notice).toMatchObject({ error: "storageFailed" });
    expect(document.activeElement).not.toBe(document.body);
  });
});
