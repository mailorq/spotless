// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useKeptFocus } from "../../app/keptFocus";
import { useLocaleStore } from "../../i18n";
import { type AlbumItem, library } from "../../ipc/library";
import { playlists } from "../../ipc/playlists";
import { useBrowseStore } from "../../state/browse";
import { useAlbums, useArtists, useGroups, usePlaylists } from "../../state/library";
import { usePlaylistDialogs } from "../../state/playlistDialogs";
import { album, artist, deferred, pagesOf, playlist, settle } from "../../test-fixtures";
import { LibraryPanel } from "./LibraryPanel";

vi.mock("../../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn(), groupTracks: vi.fn() },
}));
vi.mock("../../ipc/playlists", () => ({
  playlists: { tracks: vi.fn(() => Promise.resolve([])), chooseCover: vi.fn(), removeCover: vi.fn() },
}));

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

async function withLists(
  albums: ReturnType<typeof album>[],
  artists: ReturnType<typeof artist>[],
  playlists: ReturnType<typeof playlist>[] = [],
) {
  const playlistPages = pagesOf(playlists);
  const albumPages = pagesOf(albums);
  const artistPages = pagesOf(artists);
  await act(async () => {
    await usePlaylists.getState().open(playlistPages);
    await useAlbums.getState().open(albumPages);
    await useArtists.getState().open(artistPages);
  });
  return { playlistPages, albumPages, artistPages };
}

function options() {
  return screen.getAllByRole("option");
}

describe("LibraryPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLocaleStore.setState({ locale: "en" });
    vi.mocked(library.tracks).mockResolvedValue([]);
    vi.mocked(library.albumTracks).mockResolvedValue([]);
    vi.mocked(library.artistTracks).mockResolvedValue([]);
    vi.mocked(library.groupTracks).mockResolvedValue([]);
    useGroups.setState({ counts: null });
    useBrowseStore.setState({ view: { kind: "all" } });
    usePlaylists.setState({ items: [], complete: true, error: null });
    usePlaylistDialogs.setState({ dialog: null });
  });

  it("puts the playlists right after the albums and all tracks and marks the open one", async () => {
    await withLists([album("al1")], [artist("ar1")], [playlist("pl1", { name: "Road" }), playlist("pl2")]);
    const { container } = render(<LibraryPanel collapsed={false} />);
    expect(options().map((option) => option.getAttribute("aria-label"))).toEqual([
      "Albums, 1 album",
      "All tracks, In the order they were added",
      "Road, Playlist",
      "Playlist pl2, Playlist",
      "Album al1, Album • Artist",
      "Artist ar1, Artist",
    ]);
    expect([...container.querySelectorAll(".panel__heading")].map((heading) => heading.textContent)).toEqual([
      "Playlists",
      "Albums",
      "Artists",
    ]);
    fireEvent.click(options()[2]!);
    expect(useBrowseStore.getState().view).toMatchObject({ kind: "playlist", playlist: { id: "pl1" } });
    expect(options()[2]).toHaveAttribute("aria-selected", "true");
    fireEvent.click(options()[0]!);
    expect(useBrowseStore.getState().view).toEqual({ kind: "albums" });
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
    await settle();
  });

  it("holds the albums back until every playlist is loaded", async () => {
    const many = Array.from({ length: 501 }, (_, index) => playlist(`pl${index}`));
    const { playlistPages } = await withLists([album("al1")], [], many);
    render(<LibraryPanel collapsed={false} />);
    expect(playlistPages).toHaveBeenCalledTimes(1);
    const list = screen.getByRole("listbox");
    await act(async () => {
      list.scrollTop = 501 * 64;
      list.dispatchEvent(new Event("scroll"));
    });
    await flush();
    expect(playlistPages).toHaveBeenLastCalledWith(500, 500);
    await act(async () => {
      list.scrollTop = 510 * 64;
      list.dispatchEvent(new Event("scroll"));
    });
    expect(screen.getByRole("option", { name: /Album al1/ })).toBeInTheDocument();
  });

  it("offers to load a complete list again after a refresh that failed", async () => {
    const { playlistPages } = await withLists([album("al1")], [], [playlist("pl1", { name: "Road" })]);
    render(<LibraryPanel collapsed={false} />);
    playlistPages.mockRejectedValueOnce("storageFailed");
    await act(() => usePlaylists.getState().refresh());
    expect(screen.getByRole("option", { name: "Road, Playlist" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: /Album al1/ })).toBeInTheDocument();
    playlistPages.mockResolvedValueOnce([playlist("pl1", { name: "Street" })]);
    await act(async () => fireEvent.click(screen.getByRole("option", { name: /again/i })));
    expect(screen.getByRole("option", { name: "Street, Playlist" })).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: /again/i })).not.toBeInTheDocument();
  });

  it("starts a new playlist from its header, also when collapsed to covers", async () => {
    await withLists([], []);
    const { rerender } = render(<LibraryPanel collapsed={false} />);
    fireEvent.click(screen.getByRole("button", { name: "New playlist" }));
    expect(usePlaylistDialogs.getState().dialog).toEqual({ kind: "create" });
    rerender(<LibraryPanel collapsed />);
    expect(screen.getByRole("button", { name: "New playlist" })).toHaveAttribute("title", "New playlist");
  });

  it("renames and deletes a playlist from its menu and with F2 and Delete", async () => {
    const road = playlist("pl1", { name: "Road" });
    await withLists([album("al1")], [], [road]);
    render(<LibraryPanel collapsed={false} />);
    const card = screen.getByRole("option", { name: "Road, Playlist" });
    const dialog = () => usePlaylistDialogs.getState().dialog;

    fireEvent.contextMenu(card);
    const menu = screen.getByRole("menu", { name: "Actions for Road" });
    expect(within(menu).getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
      "Rename…",
      "Choose cover…",
      "Delete…",
    ]);
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Rename…" }));
    expect(dialog()).toEqual({ kind: "rename", playlist: road });
    expect(document.activeElement).toBe(card);

    for (const init of [{ key: "F10", shiftKey: true }, { key: "ContextMenu" }]) {
      fireEvent.keyDown(card, init);
      fireEvent.click(screen.getByRole("menuitem", { name: "Delete…" }));
      expect(dialog()).toEqual({ kind: "delete", playlist: road, from: "panel" });
      usePlaylistDialogs.getState().close();
    }

    fireEvent.keyDown(card, { key: "F2" });
    expect(dialog()).toEqual({ kind: "rename", playlist: road });
    fireEvent.keyDown(card, { key: "Delete" });
    expect(dialog()).toEqual({ kind: "delete", playlist: road, from: "panel" });
  });

  it("shows the covers of playlists and albums, and artists by their initial", async () => {
    mockConvertFileSrc("windows");
    await withLists([album("al1", { cover: "c2" }), album("al2")], [artist("ar1")], [playlist("pl1", { cover: "c1" })]);
    render(<LibraryPanel collapsed={false} />);
    const pictures = () => options().map((option) => option.querySelector("img")?.getAttribute("src") ?? null);
    expect(pictures()).toEqual([
      null,
      null,
      "http://cover.localhost/c1-small",
      "http://cover.localhost/c2-small",
      null,
      null,
    ]);
    act(() => usePlaylists.getState().edit((cards) => cards.map((card) => ({ ...card, cover: "c3" }))));
    expect(pictures()[2]).toBe("http://cover.localhost/c3-small");
  });

  it("changes the cover of a playlist from its menu and returns to its card", async () => {
    mockConvertFileSrc("windows");
    vi.mocked(playlists.chooseCover).mockResolvedValue(playlist("pl1", { cover: "picked", ownCover: true }));
    await withLists([], [], [playlist("pl1", { name: "Road" })]);
    render(<LibraryPanel collapsed />);
    const card = screen.getByRole("option", { name: "Road, Playlist" });
    fireEvent.keyDown(card, { key: "ContextMenu" });
    await act(async () => fireEvent.click(screen.getByRole("menuitem", { name: "Choose cover…" })));
    expect(playlists.chooseCover).toHaveBeenCalledExactlyOnceWith("pl1");
    expect(card.querySelector("img")).toHaveAttribute("src", "http://cover.localhost/picked-small");
    expect(document.activeElement).toBe(card);
    fireEvent.keyDown(card, { key: "ContextMenu" });
    expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
      "Rename…",
      "Change cover…",
      "Remove cover",
      "Delete…",
    ]);
  });

  it("ends the albums and the artists with the tracks that have none", async () => {
    await withLists([album("al1")], [artist("ar1")]);
    act(() => useGroups.setState({ counts: { noAlbum: 12, noArtist: 1 } }));
    const { container, rerender } = render(<LibraryPanel collapsed={false} />);
    const names = () => options().map((option) => option.getAttribute("aria-label"));
    expect(names()).toEqual([
      "Albums, 1 album",
      "All tracks, In the order they were added",
      "Album al1, Album • Artist",
      "No album, 12 tracks",
      "Artist ar1, Artist",
      "Unknown artist, 1 track",
    ]);
    expect(options().map((option) => option.getAttribute("aria-posinset"))).toEqual(["1", "2", "3", "4", "5", "6"]);
    expect(options()[5]).toHaveAttribute("aria-setsize", "6");
    rerender(<LibraryPanel collapsed />);
    expect(options()[3]).toHaveAttribute("title", "No album\n12 tracks");

    // A library whose files have no tags at all has these cards only.
    await withLists([], []);
    expect(names().slice(1)).toEqual(["No album, 12 tracks", "Unknown artist, 1 track"]);
    expect(container.querySelectorAll(".panel__heading")).toHaveLength(2);
    act(() => useGroups.setState({ counts: { noAlbum: 0, noArtist: 0 } }));
    expect(names()).toHaveLength(1);
    expect(container.querySelectorAll(".panel__heading")).toHaveLength(0);
    act(() => useGroups.setState({ counts: null }));
    expect(names()).toHaveLength(1);
  });

  it("holds a group back until its list is loaded to the end", async () => {
    await withLists(Array.from({ length: 501 }, (_, index) => album(`al${index}`)), [artist("ar1")]);
    act(() => useGroups.setState({ counts: { noAlbum: 2, noArtist: 2 } }));
    render(<LibraryPanel collapsed={false} />);
    const list = screen.getByRole("listbox");
    const scrollTo = async (row: number) => {
      await act(async () => {
        list.scrollTop = row * 64;
        list.dispatchEvent(new Event("scroll"));
      });
      await flush();
    };
    await act(async () => {
      useAlbums.setState({ loading: true });
    });
    await scrollTo(501);
    expect(screen.queryByRole("option", { name: /No album/ })).not.toBeInTheDocument();
    act(() => useAlbums.setState({ loading: false }));
    await flush();
    await scrollTo(510);
    expect(screen.getByRole("option", { name: "No album, 2 tracks" })).toBeInTheDocument();
  });

  it("opens a group with a click and with the keyboard and marks it", async () => {
    await withLists([album("al1")], []);
    act(() => useGroups.setState({ counts: { noAlbum: 12, noArtist: 1 } }));
    const onNavigate = vi.fn();
    render(<LibraryPanel collapsed={false} onNavigate={onNavigate} />);
    const noAlbum = screen.getByRole("option", { name: /No album/ });
    fireEvent.click(noAlbum);
    expect(useBrowseStore.getState().view).toEqual({ kind: "noAlbum", trackCount: 12 });
    expect(library.groupTracks).toHaveBeenLastCalledWith("noAlbum", 500, 0);
    expect(noAlbum).toHaveAttribute("aria-selected", "true");

    act(() => noAlbum.focus());
    fireEvent.keyDown(noAlbum, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Unknown artist");
    fireEvent.keyDown(document.activeElement!, { key: "Enter" });
    expect(useBrowseStore.getState().view).toEqual({ kind: "noArtist", trackCount: 1 });
    expect(noAlbum).toHaveAttribute("aria-selected", "false");
    expect(onNavigate).toHaveBeenCalledTimes(2);
    fireEvent.contextMenu(noAlbum);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    await settle();
  });

  it("leaves these keys and the menu alone on albums", async () => {
    await withLists([album("al1")], []);
    render(<LibraryPanel collapsed={false} />);
    const card = screen.getByRole("option", { name: /Album al1/ });
    fireEvent.keyDown(card, { key: "Delete" });
    fireEvent.keyDown(card, { key: "F2" });
    fireEvent.contextMenu(card);
    expect(usePlaylistDialogs.getState().dialog).toBeNull();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  });

  it("lists the wall, all tracks, then the albums, then the artists with a caption each", async () => {
    await withLists(
      [album("al1", { title: "First", artist: "Band" }), album("al2", { title: "Untagged", artist: null })],
      [artist("ar1", { name: "élan vital" })],
    );
    render(<LibraryPanel collapsed={false} />);
    const listbox = screen.getByRole("listbox", { name: "Library" });
    expect(within(listbox).getAllByRole("option").map((option) => option.getAttribute("aria-label"))).toEqual([
      "Albums, 2 albums",
      "All tracks, In the order they were added",
      "First, Album • Band",
      "Untagged, Album",
      "élan vital, Artist",
    ]);
    expect(listbox.querySelector(".cover__letter")?.textContent).toBe("É");
    expect(options()[1]).toHaveAttribute("aria-selected", "true");
    expect(options()[1]).toHaveAttribute("aria-setsize", "5");
    expect(options()[4]).toHaveAttribute("aria-posinset", "5");
  });

  it("holds the artists back until every album is loaded", async () => {
    const albums = Array.from({ length: 501 }, (_, index) => album(`al${index}`));
    const { albumPages } = await withLists(albums, [artist("ar1")]);
    render(<LibraryPanel collapsed={false} />);
    expect(screen.queryByText("Artist ar1")).not.toBeInTheDocument();
    expect(options()[0]).toHaveAttribute("aria-setsize", "-1");
    const list = screen.getByRole("listbox");
    await act(async () => {
      list.scrollTop = 501 * 64;
      list.dispatchEvent(new Event("scroll"));
    });
    await flush();
    expect(albumPages).toHaveBeenLastCalledWith(500, 500);
    expect(useAlbums.getState().complete).toBe(true);
  });

  it("opens a view on click, Enter and Space and calls back for the sliding panel", async () => {
    await withLists([album("al1")], [artist("ar1")]);
    const onNavigate = vi.fn();
    render(<LibraryPanel collapsed={false} onNavigate={onNavigate} />);
    fireEvent.click(screen.getByRole("option", { name: /Album al1/ }));
    expect(useBrowseStore.getState().view).toMatchObject({ kind: "album", album: { id: "al1" } });
    expect(library.albumTracks).toHaveBeenCalledWith("al1", 500, 0);
    const artistOption = screen.getByRole("option", { name: /Artist ar1/ });
    fireEvent.keyDown(artistOption, { key: "Enter" });
    expect(useBrowseStore.getState().view).toMatchObject({ kind: "artist", artist: { id: "ar1" } });
    fireEvent.keyDown(screen.getByRole("option", { name: /All tracks/ }), { key: " " });
    expect(useBrowseStore.getState().view).toEqual({ kind: "all" });
    expect(onNavigate).toHaveBeenCalledTimes(3);
    await flush();
    expect(screen.getByRole("option", { name: /All tracks/ })).toHaveAttribute("aria-selected", "true");
  });

  it("has one tab stop and moves with the arrow keys past the group labels", async () => {
    await withLists([album("al1")], [artist("ar1")]);
    render(<LibraryPanel collapsed={false} />);
    const [wall, all, first] = options();
    expect(wall).toHaveAttribute("tabindex", "0");
    expect(all).toHaveAttribute("tabindex", "-1");
    expect(first).toHaveAttribute("tabindex", "-1");
    act(() => wall!.focus());
    fireEvent.keyDown(wall!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(all);
    fireEvent.keyDown(all!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Album al1");
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Artist ar1");
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Artist ar1");
    fireEvent.keyDown(document.activeElement!, { key: "Home" });
    expect(document.activeElement).toBe(wall);
    await settle();
  });

  it("keeps the names for assistive technology and as tooltips when collapsed to covers", async () => {
    await withLists([album("al1", { title: "Night", artist: "Band" })], []);
    render(<LibraryPanel collapsed />);
    const option = screen.getByRole("option", { name: "Night, Album • Band" });
    expect(option).toHaveAttribute("title", "Night\nAlbum • Band");
  });

  it("offers to load a list again after it failed", async () => {
    const pages = vi.fn().mockRejectedValueOnce("storageFailed").mockResolvedValue([album("al1")]);
    await act(async () => {
      await useAlbums.getState().open(pages);
    });
    render(<LibraryPanel collapsed={false} />);
    fireEvent.click(screen.getByRole("option", { name: /could not be loaded/ }));
    await flush();
    expect(screen.getByRole("option", { name: /Album al1/ })).toBeInTheDocument();
  });

  describe("the focus", () => {
    function Panel() {
      useKeptFocus();
      return <LibraryPanel collapsed={false} />;
    }

    it("stays on the offer to load again and goes to the first entry that comes", async () => {
      const first = deferred<AlbumItem[]>();
      const second = deferred<AlbumItem[]>();
      const pages = vi.fn().mockRejectedValueOnce("storageFailed");
      pages.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
      await act(async () => {
        await useAlbums.getState().open(pages);
      });
      render(<Panel />);
      const row = screen.getByRole("option", { name: /could not be loaded/ });
      act(() => row.focus());
      fireEvent.keyDown(row, { key: "Enter" });
      expect(row).toHaveFocus();
      expect(row).toHaveAccessibleName("Loading…");
      await act(async () => first.reject("storageFailed"));
      expect(row).toHaveFocus();
      expect(row).toHaveAccessibleName(/could not be loaded/);
      fireEvent.keyDown(row, { key: "Enter" });
      await act(async () => second.resolve([album("al1"), album("al2")]));
      expect(document.activeElement).toHaveAccessibleName("Album al1, Album • Artist");
    });

    it("goes to the next card when the one that had it is gone", async () => {
      await withLists([album("al1")], [artist("ar1")]);
      act(() => useGroups.setState({ counts: { noAlbum: 2, noArtist: 0 } }));
      render(<Panel />);
      act(() => screen.getByRole("option", { name: /No album/ }).focus());
      await act(async () => useGroups.setState({ counts: { noAlbum: 0, noArtist: 0 } }));
      expect(document.activeElement).toHaveAccessibleName("Artist ar1, Artist");
      await act(async () => useArtists.getState().edit(() => []));
      expect(document.activeElement).toHaveAccessibleName("Album al1, Album • Artist");
    });
  });
});
