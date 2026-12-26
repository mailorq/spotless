// SPDX-License-Identifier: GPL-3.0-or-later
import { library } from "../ipc/library";
import { album, artist, pagesOf, track, tracks } from "../test-fixtures";
import { useBrowseStore, useTrackList, type View } from "./browse";
import { keepPlace } from "./leftView";
import { useAlbums } from "./library";
import { backToWall, openFromWall, useWallStore } from "./wall";

vi.mock("../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn(), searchTracks: vi.fn() },
}));

const wall: View = { kind: "albums" };
const browse = () => useBrowseStore.getState();
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
  vi.mocked(library.albumTracks).mockResolvedValue([track("x")]);
  vi.mocked(library.artistTracks).mockResolvedValue([track("y")]);
  vi.mocked(library.searchTracks).mockResolvedValue([]);
  useAlbums.setState({ items: [album("al1"), album("al2")], complete: true, error: null });
  browse().open(wall);
});

describe("the wall of albums", () => {
  it("has no tracks and asks for none", async () => {
    browse().open({ kind: "all" });
    await flush();
    browse().open(wall);
    expect(useTrackList.getState()).toMatchObject({ items: [], complete: true, loading: false });
    vi.mocked(library.tracks).mockClear();
    await useTrackList.getState().refresh();
    expect(useTrackList.getState().items).toEqual([]);
    expect(library.tracks).not.toHaveBeenCalled();
  });

  it("comes back from an album of it in its old place and asks for the focus", async () => {
    keepPlace(wall, { offset: 640, row: 1 });
    openFromWall(album("al2"));
    expect(browse().view).toMatchObject({ kind: "album", album: { id: "al2" } });
    expect(useWallStore.getState()).toEqual({ opened: "album:al2", focus: false });
    await flush();
    backToWall();
    expect(browse().view).toEqual(wall);
    expect(browse().start).toEqual({ offset: 640, row: 1 });
    expect(useWallStore.getState()).toEqual({ opened: null, focus: true });
    useWallStore.setState({ focus: false });
  });

  it("leads back after a search, and not after any other view", async () => {
    openFromWall(album("al2"));
    browse().open({ kind: "search", query: "x", trackCount: 0 });
    expect(useWallStore.getState().opened).toBe("album:al2");
    browse().open({ kind: "album", album: album("al2") });
    expect(useWallStore.getState().opened).toBe("album:al2");
    browse().open({ kind: "artist", artist: artist("ar1") });
    expect(useWallStore.getState().opened).toBeNull();
    browse().open({ kind: "album", album: album("al2") });
    backToWall();
    expect(browse().view.kind).toBe("album");
    await flush();
  });

  it("gives way to the tracks of a library without albums, once that is known", async () => {
    useAlbums.setState({ items: [], complete: false });
    expect(browse().view).toEqual(wall);
    useAlbums.setState({ error: "storageFailed" });
    expect(browse().view).toEqual(wall);
    useAlbums.setState({ complete: true, error: null });
    expect(browse().view).toEqual({ kind: "all" });
    await flush();
    expect(useTrackList.getState().items).toHaveLength(3);
  });
});
