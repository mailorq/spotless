// SPDX-License-Identifier: GPL-3.0-or-later
import { library, listenToLibrary } from "../ipc/library";
import { album, artist, pagesOf, track, tracks } from "../test-fixtures";
import { albumOf, connectLibrary, refreshLibrary, useBrowseStore, useTrackList } from "./browse";
import { useAlbums, useArtists, useLibraryStore } from "./library";

vi.mock("../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albums: vi.fn(), artists: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn() },
  listenToLibrary: vi.fn(),
}));

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("browsing", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLibraryStore.setState({ byId: new Map() });
    useAlbums.setState({ items: [], complete: false, source: null });
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
    vi.mocked(library.albums).mockImplementation(pagesOf([album("al1")]));
    vi.mocked(library.artists).mockImplementation(pagesOf([artist("ar1")]));
    vi.mocked(library.albumTracks).mockResolvedValue([track("x", { albumId: "al1" })]);
    vi.mocked(library.artistTracks).mockResolvedValue([track("y")]);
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
    expect(albumOf(track("b", { albumId: "al9", album: "Elsewhere" }))).toEqual({
      id: "al9",
      title: "Elsewhere",
      artist: null,
      year: null,
      trackCount: null,
    });
    expect(albumOf(track("c"))).toBeNull();
  });
});
