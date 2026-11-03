// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { library } from "../../ipc/library";
import { useBrowseStore } from "../../state/browse";
import { useAlbums, useArtists } from "../../state/library";
import { album, artist, pagesOf, settle } from "../../test-fixtures";
import { LibraryPanel } from "./LibraryPanel";

vi.mock("../../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn() },
}));

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

async function withLists(albums: ReturnType<typeof album>[], artists: ReturnType<typeof artist>[]) {
  const albumPages = pagesOf(albums);
  const artistPages = pagesOf(artists);
  await act(async () => {
    await useAlbums.getState().open(albumPages);
    await useArtists.getState().open(artistPages);
  });
  return { albumPages, artistPages };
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
    useBrowseStore.setState({ view: { kind: "all" } });
  });

  it("lists all tracks, then the albums, then the artists with a caption each", async () => {
    await withLists(
      [album("al1", { title: "First", artist: "Band" }), album("al2", { title: "Untagged", artist: null })],
      [artist("ar1", { name: "élan vital" })],
    );
    render(<LibraryPanel collapsed={false} />);
    const listbox = screen.getByRole("listbox", { name: "Library" });
    expect(within(listbox).getAllByRole("option").map((option) => option.getAttribute("aria-label"))).toEqual([
      "All tracks, In the order they were added",
      "First, Album • Band",
      "Untagged, Album",
      "élan vital, Artist",
    ]);
    expect(listbox.querySelector(".cover__letter")?.textContent).toBe("É");
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
    expect(options()[0]).toHaveAttribute("aria-setsize", "4");
    expect(options()[3]).toHaveAttribute("aria-posinset", "4");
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
    const [all, first] = options();
    expect(all).toHaveAttribute("tabindex", "0");
    expect(first).toHaveAttribute("tabindex", "-1");
    act(() => all!.focus());
    fireEvent.keyDown(all!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Album al1");
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Artist ar1");
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toHaveTextContent("Artist ar1");
    fireEvent.keyDown(document.activeElement!, { key: "Home" });
    expect(document.activeElement).toHaveTextContent("All tracks");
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

  it("translates the captions", async () => {
    useLocaleStore.setState({ locale: "ru" });
    await withLists([album("al1", { title: "Ночь", artist: "Группа" })], [artist("ar1", { name: "Певица" })]);
    render(<LibraryPanel collapsed={false} />);
    expect(screen.getByRole("listbox", { name: "Медиатека" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Ночь, Альбом • Группа" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Певица, Исполнитель" })).toBeInTheDocument();
  });
});
