// SPDX-License-Identifier: GPL-3.0-or-later
// Pictures in the rows and in the header of the open view, and the header of the groups.
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { library, type TrackSummary } from "../../ipc/library";
import { player } from "../../ipc/player";
import { type PlaylistEntry, playlists } from "../../ipc/playlists";
import { refreshLibrary, useBrowseStore, useTrackList, type View } from "../../state/browse";
import { useAlbums, useArtists, useGroups, usePlaylists } from "../../state/library";
import { useNoticeStore } from "../../state/notices";
import { usePlayerStore } from "../../state/player";
import { removeFromPlaylist } from "../../state/playlists";
import { album, deferred, entries, pagesOf, playlist, settle, track, tracks } from "../../test-fixtures";
import { TrackList } from "./TrackList";

vi.mock("../../ipc/player", () => ({ MAX_QUEUE: 100_000, player: { playList: vi.fn(), toggle: vi.fn() } }));
vi.mock("../../ipc/library", () => ({
  MAX_PAGE: 500,
  library: {
    tracks: vi.fn(),
    albums: vi.fn(),
    artists: vi.fn(),
    albumTracks: vi.fn(),
    groups: vi.fn(),
    groupTracks: vi.fn(),
  },
}));
vi.mock("../../ipc/playlists", () => ({
  playlists: { list: vi.fn(), tracks: vi.fn(), remove: vi.fn(), chooseCover: vi.fn(), removeCover: vi.fn() },
}));

const small = (cover: string) => `http://cover.localhost/${cover}-small`;
const large = (cover: string) => `http://cover.localhost/${cover}`;
const inHeader = () => document.querySelector(".view__header .cover img")?.getAttribute("src") ?? null;
const inRows = () => [...document.querySelectorAll(".tracks .cover")].map((cover) => cover.querySelector("img")?.src ?? null);
const heading = () => screen.getByRole("heading", { level: 2 });
const rows = () => screen.getAllByRole("row").filter((row) => row.hasAttribute("data-index"));

async function show(view: View) {
  act(() => useBrowseStore.getState().open(view));
  render(<TrackList />);
  await settle();
}

let stored: PlaylistEntry[];

async function showPlaylist(items: TrackSummary[], card = playlist("pl1", { trackCount: items.length })) {
  stored = entries(items);
  vi.mocked(playlists.list).mockImplementation(pagesOf([card]));
  await usePlaylists.getState().open(playlists.list);
  await show({ kind: "playlist", playlist: card });
}

beforeEach(async () => {
  vi.resetAllMocks();
  mockConvertFileSrc("windows");
  usePlayerStore.setState({ state: null, queue: null });
  useNoticeStore.setState({ notice: null, announcement: null });
  useGroups.setState({ counts: null });
  vi.mocked(player.playList).mockResolvedValue(undefined);
  vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(2)));
  vi.mocked(library.albums).mockResolvedValue([]);
  vi.mocked(library.artists).mockResolvedValue([]);
  vi.mocked(library.groups).mockResolvedValue({ noAlbum: 0, noArtist: 0 });
  vi.mocked(playlists.list).mockResolvedValue([]);
  vi.mocked(playlists.tracks).mockImplementation(async (_, limit, offset) => stored.slice(offset, offset + limit));
  await usePlaylists.getState().open(playlists.list);
  await useAlbums.getState().open(library.albums);
  await useArtists.getState().open(library.artists);
});
afterEach(settle);

describe("the covers of a view", () => {
  it("are small in the rows, with the placeholder where there is none", async () => {
    vi.mocked(library.tracks).mockImplementation(pagesOf([track("a", { cover: "c1" }), track("b")]));
    await show({ kind: "all" });
    expect(inRows()).toEqual([small("c1"), null]);
    expect(inHeader()).toBeNull();
  });

  it("show an album in its header as it was opened, then as its first track has it", async () => {
    const page = deferred<TrackSummary[]>();
    vi.mocked(library.albumTracks).mockReturnValue(page.promise);
    // Opened from a track with a picture of its own.
    await show({ kind: "album", album: album("al1", { cover: "of-a-track" }) });
    expect(inHeader()).toBe(large("of-a-track"));
    await act(async () => page.resolve([track("a", { cover: "of-the-album" }), track("b", { cover: "of-a-track" })]));
    expect(inHeader()).toBe(large("of-the-album"));

    vi.mocked(library.albumTracks).mockResolvedValue([track("a", { cover: "newer" })]);
    await act(() => refreshLibrary());
    expect(inHeader()).toBe(large("newer"));
    vi.mocked(library.albumTracks).mockResolvedValue([track("a")]);
    await act(() => refreshLibrary());
    expect(inHeader()).toBeNull();
  });

  it("show a playlist with that of its first track, which changes with the rows", async () => {
    vi.mocked(playlists.remove).mockImplementation(async (_, items) => {
      stored = stored.filter((entry) => !items.includes(entry.item));
      return null;
    });
    // A card from the results of a search can be older than the playlist.
    await showPlaylist([track("a", { cover: "c1" }), track("b", { cover: "c2" })]);
    expect(inHeader()).toBe(large("c1"));
    act(() => void removeFromPlaylist("pl1", [useTrackList.getState().items[0]!]));
    expect(inHeader()).toBe(large("c2"));
  });

  it("change for a playlist from the menu of its header, which gets the focus back", async () => {
    vi.mocked(playlists.chooseCover).mockResolvedValue(playlist("pl1", { cover: "picked", ownCover: true }));
    vi.mocked(playlists.removeCover).mockResolvedValue(playlist("pl1", { cover: "c1" }));
    await showPlaylist([track("a", { cover: "c1" })], playlist("pl1", { name: "Road", trackCount: 1, cover: "c1" }));
    const more = screen.getByRole("button", { name: "More actions for Road" });
    const items = () => screen.getAllByRole("menuitem").map((item) => item.textContent);

    fireEvent.click(more);
    expect(items()).toEqual(["Rename…", "Choose cover…", "Delete…"]);
    await act(async () => fireEvent.click(screen.getByRole("menuitem", { name: "Choose cover…" })));
    expect(playlists.chooseCover).toHaveBeenCalledExactlyOnceWith("pl1");
    expect(inHeader()).toBe(large("picked"));
    expect(more).toHaveFocus();
    expect(useNoticeStore.getState().announcement?.text).toContain("new cover");

    fireEvent.click(more);
    expect(items()).toEqual(["Rename…", "Change cover…", "Remove cover", "Delete…"]);
    await act(async () => fireEvent.click(screen.getByRole("menuitem", { name: "Remove cover" })));
    await settle();
    expect(playlists.removeCover).toHaveBeenCalledExactlyOnceWith("pl1");
    expect(inHeader()).toBe(large("c1"));
    expect(more).toHaveFocus();
    expect(useNoticeStore.getState().announcement?.text).toContain("is removed");
  });

  it("cannot be changed again before the last change is done", async () => {
    const answer = deferred<null>();
    vi.mocked(playlists.chooseCover).mockReturnValueOnce(answer.promise);
    await showPlaylist([track("a")], playlist("pl1", { name: "Road", trackCount: 1, cover: "own", ownCover: true }));
    const openMenu = () => fireEvent.click(screen.getByRole("button", { name: "More actions for Road" }));
    const item = (name: string) => screen.getByRole("menuitem", { name });
    openMenu();
    await act(async () => fireEvent.click(item("Change cover…")));
    openMenu();
    expect(item("Change cover…")).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(item("Remove cover"));
    expect(item("Remove cover")).toHaveAttribute("aria-disabled", "true");
    expect(playlists.removeCover).not.toHaveBeenCalled();
    await act(async () => answer.resolve(null));
    expect(item("Remove cover")).not.toHaveAttribute("aria-disabled");
  });

  it("say nothing when the user closes the file dialog", async () => {
    vi.mocked(playlists.chooseCover).mockResolvedValue(null);
    await showPlaylist([track("a", { cover: "c1" })], playlist("pl1", { name: "Road", cover: "c1" }));
    fireEvent.click(screen.getByRole("button", { name: "More actions for Road" }));
    await act(async () => fireEvent.click(screen.getByRole("menuitem", { name: "Choose cover…" })));
    expect(inHeader()).toBe(large("c1"));
    expect(useNoticeStore.getState()).toMatchObject({ notice: null, announcement: null });
  });
});

describe("the view of a group", () => {
  it("has the title and the count of the group, and plays its tracks", async () => {
    vi.mocked(library.groupTracks).mockImplementation((_, limit, offset) =>
      pagesOf([track("a", { cover: "c1" }), track("b")])(limit, offset),
    );
    for (const [kind, title] of [
      ["noAlbum", "No album"],
      ["noArtist", "Unknown artist"],
    ] as const) {
      act(() => useBrowseStore.getState().open({ kind, trackCount: 2 }));
      const { unmount } = render(<TrackList />);
      await settle();
      expect(heading()).toHaveTextContent(title);
      expect(screen.getByText("2 tracks")).toBeInTheDocument();
      expect(inHeader()).toBeNull();
      expect(document.querySelector(".view__header .cover")).toHaveClass(
        kind === "noArtist" ? "cover--round" : "cover--square",
      );

      fireEvent.click(screen.getByRole("button", { name: "Play" }));
      await settle();
      expect(player.playList).toHaveBeenLastCalledWith({ kind }, null);
      fireEvent.doubleClick(rows()[1]!);
      await settle();
      expect(player.playList).toHaveBeenLastCalledWith({ kind }, { position: 1, trackId: "b" });
      unmount();
    }
  });

  it("knows its count before every page is loaded", async () => {
    vi.mocked(library.groupTracks).mockImplementation((_, limit, offset) => pagesOf(tracks(700))(limit, offset));
    await show({ kind: "noAlbum", trackCount: 700 });
    expect(screen.getByText("700 tracks")).toBeInTheDocument();
    expect(screen.getByRole("grid")).toHaveAttribute("aria-rowcount", "701");
  });

  it("stays open without tracks when the last of them gets an album", async () => {
    vi.mocked(library.groupTracks).mockResolvedValue([track("a")]);
    await show({ kind: "noAlbum", trackCount: 1 });
    vi.mocked(library.groupTracks).mockResolvedValue([]);
    await act(() => refreshLibrary());
    expect(heading()).toHaveTextContent("No album");
    expect(screen.getByText("There are no tracks here.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Play" })).not.toBeInTheDocument();
  });
});
