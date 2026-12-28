// SPDX-License-Identifier: GPL-3.0-or-later
import { type GroupCounts, library, listenToLibrary } from "../ipc/library";
import { playlists } from "../ipc/playlists";
import { album, artist, deferred, entries, listed, pagesOf, playlist, track, tracks } from "../test-fixtures";
import { albumOf, connectLibrary, refreshLibrary, useBrowseStore, useTrackList, viewKey, viewSource } from "./browse";
import { useAlbums, useArtists, useGroups, useLibraryStore, usePlaylists } from "./library";

vi.mock("../ipc/library", () => ({
  MAX_PAGE: 500,
  library: {
    tracks: vi.fn(),
    albums: vi.fn(),
    artists: vi.fn(),
    albumTracks: vi.fn(),
    artistTracks: vi.fn(),
    searchTracks: vi.fn(),
    groups: vi.fn(),
    groupTracks: vi.fn(),
  },
  listenToLibrary: vi.fn(),
}));
vi.mock("../ipc/playlists", () => ({ playlists: { list: vi.fn(), tracks: vi.fn() } }));

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("browsing", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLibraryStore.setState({ byId: new Map() });
    useAlbums.setState({ items: [], complete: false, source: null });
    useGroups.setState({ counts: null });
    vi.mocked(library.groups).mockResolvedValue({ noAlbum: 0, noArtist: 0 });
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
    vi.mocked(library.albums).mockImplementation(pagesOf([album("al1")]));
    vi.mocked(library.artists).mockImplementation(pagesOf([artist("ar1")]));
    vi.mocked(library.albumTracks).mockResolvedValue([track("x", { albumId: "al1" })]);
    vi.mocked(library.artistTracks).mockResolvedValue([track("y")]);
    vi.mocked(playlists.list).mockImplementation(pagesOf([playlist("pl1")]));
  });

  it("gives every entry of a playlist its own row, also when a track is in it twice", async () => {
    const pages = pagesOf(entries([track("a"), track("b"), track("a")]));
    vi.mocked(playlists.tracks).mockImplementation((_, limit, offset) => pages(limit, offset));
    const view = { kind: "playlist", playlist: playlist("pl1") } as const;
    useBrowseStore.getState().open(view);
    await flush();
    expect(playlists.tracks).toHaveBeenCalledWith("pl1", 500, 0);
    expect(viewKey(view)).toBe("playlist:pl1");
    expect(useTrackList.getState().items.map((row) => [row.id, row.track.id, row.item])).toEqual([
      ["1", "a", 1],
      ["2", "b", 2],
      ["3", "a", 3],
    ]);
    expect(useLibraryStore.getState().byId.has("b")).toBe(true);
  });

  it("brings the open playlist up to date when the playlists are loaded again", async () => {
    vi.mocked(playlists.tracks).mockResolvedValue([]);
    await usePlaylists.getState().open(playlists.list);
    useBrowseStore.getState().open({ kind: "playlist", playlist: playlist("pl1") });
    vi.mocked(playlists.list).mockImplementation(pagesOf([playlist("pl1", { name: "Renamed", trackCount: 8 })]));
    await refreshLibrary();
    expect(useBrowseStore.getState().view).toEqual({
      kind: "playlist",
      playlist: playlist("pl1", { name: "Renamed", trackCount: 8 }),
    });

    vi.mocked(playlists.tracks).mockResolvedValue(entries([track("a", { cover: "picked" })]));
    const chosen = playlist("pl1", { name: "Renamed", trackCount: 8, cover: "picked", ownCover: true });
    vi.mocked(playlists.list).mockImplementation(pagesOf([chosen]));
    await refreshLibrary();
    expect(useBrowseStore.getState().view).toEqual({ kind: "playlist", playlist: chosen });
  });

  it("opens the tracks of a group and pages through them", async () => {
    const pages = pagesOf(tracks(502));
    vi.mocked(library.groupTracks).mockImplementation((_, limit, offset) => pages(limit, offset));
    for (const kind of ["noAlbum", "noArtist"] as const) {
      const view = { kind, trackCount: 502 };
      expect(viewSource(view)).toEqual({ kind });
      expect(viewKey(view)).toBe(kind);
      useBrowseStore.getState().open(view);
      await flush();
      expect(library.groupTracks).toHaveBeenLastCalledWith(kind, 500, 0);
      await useTrackList.getState().loadMore();
      expect(library.groupTracks).toHaveBeenLastCalledWith(kind, 500, 500);
      expect(useTrackList.getState().items).toHaveLength(502);
    }
  });

  it("counts the groups with the first pages and after every change; the open one follows", async () => {
    let changed: () => void = () => {};
    vi.mocked(listenToLibrary).mockImplementation(async (callback) => {
      changed = callback;
      return () => {};
    });
    vi.mocked(library.groupTracks).mockResolvedValue([]);
    vi.mocked(library.groups).mockResolvedValue({ noAlbum: 4, noArtist: 1 });
    useBrowseStore.setState({ view: { kind: "all" } });
    await connectLibrary();
    await flush();
    expect(useGroups.getState().counts).toEqual({ noAlbum: 4, noArtist: 1 });
    expect(useBrowseStore.getState().view).toEqual({ kind: "all" });

    useBrowseStore.getState().open({ kind: "noAlbum", trackCount: 4 });
    vi.mocked(library.groups).mockResolvedValue({ noAlbum: 0, noArtist: 2 });
    changed();
    await flush();
    expect(useGroups.getState().counts).toEqual({ noAlbum: 0, noArtist: 2 });
    expect(useBrowseStore.getState().view).toEqual({ kind: "noAlbum", trackCount: 0 });
  });

  it("keeps the counts it has when a count fails, and the last one asked for", async () => {
    vi.mocked(library.groups).mockResolvedValue({ noAlbum: 4, noArtist: 1 });
    await refreshLibrary();
    vi.mocked(library.groups).mockRejectedValue("storageFailed");
    await refreshLibrary();
    expect(useGroups.getState().counts).toEqual({ noAlbum: 4, noArtist: 1 });

    const early = deferred<GroupCounts>();
    vi.mocked(library.groups).mockReturnValueOnce(early.promise).mockResolvedValue({ noAlbum: 7, noArtist: 0 });
    const first = refreshLibrary();
    await refreshLibrary();
    early.resolve({ noAlbum: 1, noArtist: 1 });
    await first;
    expect(useGroups.getState().counts).toEqual({ noAlbum: 7, noArtist: 0 });
  });

  it("opens the tracks of the chosen view and remembers them", async () => {
    useBrowseStore.getState().open({ kind: "album", album: album("al1") });
    await flush();
    expect(library.albumTracks).toHaveBeenCalledWith("al1", 500, 0);
    expect(useTrackList.getState().items.map((item) => item.id)).toEqual(["x"]);
    useBrowseStore.getState().open({ kind: "artist", artist: artist("ar1") });
    await flush();
    expect(library.artistTracks).toHaveBeenCalledWith("ar1", 500, 0);
    expect(useLibraryStore.getState().byId.has("x")).toBe(true);
    expect(useLibraryStore.getState().byId.has("y")).toBe(true);
  });

  it("lists the tracks a search found, starting with the ones that were read with it", async () => {
    const pages = pagesOf(tracks(502));
    vi.mocked(library.searchTracks).mockImplementation((_, limit, offset) => pages(limit, offset));
    const view = { kind: "search", query: "blue train", trackCount: 502 } as const;
    expect(viewSource(view)).toEqual({ kind: "search", query: "blue train" });
    const items = listed(tracks(500));
    useBrowseStore.getState().open(view, { items, offset: 500, complete: false }, { offset: 120, row: 3 });
    expect(library.searchTracks).not.toHaveBeenCalled();
    expect(useTrackList.getState().items).toBe(items);
    expect(useBrowseStore.getState().start).toEqual({ offset: 120, row: 3 });
    await useTrackList.getState().loadMore();
    expect(library.searchTracks).toHaveBeenCalledExactlyOnceWith("blue train", 500, 500);
    expect(useTrackList.getState().items).toHaveLength(502);
    useBrowseStore.getState().open({ kind: "all" });
    expect(useBrowseStore.getState().start).toEqual({ offset: 0, row: 0 });
    await flush();
  });

  it("loads the first pages and refreshes every list when the library changes", async () => {
    let changed: () => void = () => {};
    vi.mocked(listenToLibrary).mockImplementation(async (callback) => {
      changed = callback;
      return () => {};
    });
    useBrowseStore.setState({ view: { kind: "all" } });
    await connectLibrary();
    await flush();
    expect(useTrackList.getState().items).toHaveLength(3);
    expect(usePlaylists.getState().items).toHaveLength(1);
    expect(useAlbums.getState().items).toHaveLength(1);
    expect(useArtists.getState().items).toHaveLength(1);

    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(4)));
    changed();
    await flush();
    // The rows shown are loaded again from the start, so changed counts come along.
    expect(library.tracks).toHaveBeenLastCalledWith(500, 0);
    expect(useTrackList.getState().items).toHaveLength(4);
  });

  it("starts an album over after a change, since new tracks can land anywhere in it", async () => {
    useBrowseStore.getState().open({ kind: "album", album: album("al1") });
    await flush();
    vi.mocked(library.albumTracks).mockResolvedValue([track("w", { albumId: "al1" }), track("x", { albumId: "al1" })]);
    await refreshLibrary();
    expect(library.albumTracks).toHaveBeenLastCalledWith("al1", 500, 0);
    expect(useTrackList.getState().items.map((item) => item.id)).toEqual(["w", "x"]);
  });

  it("opens the album of a track with the details of the album list when known", async () => {
    await useAlbums.getState().open(pagesOf([album("al1", { title: "Known", year: 1999 })]));
    expect(albumOf(track("a", { albumId: "al1", album: "Tag title" }))?.year).toBe(1999);
    expect(albumOf(track("b", { albumId: "al9", album: "Elsewhere", cover: "c9" }))).toEqual({
      id: "al9",
      title: "Elsewhere",
      artist: null,
      year: null,
      trackCount: null,
      cover: "c9",
    });
    expect(albumOf(track("c"))).toBeNull();
  });
});
