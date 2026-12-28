// SPDX-License-Identifier: GPL-3.0-or-later
import { library } from "../ipc/library";
import { playlists } from "../ipc/playlists";
import { album, deferred, entries, pagesOf, playlist, track, tracks } from "../test-fixtures";
import { useBrowseStore, useTrackList, type View } from "./browse";
import { libraryChanged } from "./changes";
import { keepPlace, leaveView, returnTo } from "./leftView";
import { useGroups, usePlaylists } from "./library";

vi.mock("../ipc/library", () => ({ MAX_PAGE: 500, library: { tracks: vi.fn(), albumTracks: vi.fn(), groupTracks: vi.fn() } }));
vi.mock("../ipc/playlists", () => ({ playlists: { list: vi.fn(), tracks: vi.fn() } }));

const all: View = { kind: "all" };
const elsewhere: View = { kind: "album", album: album("al1") };
const browse = () => useBrowseStore.getState();
const rows = () => useTrackList.getState().items.map((row) => row.track.id);
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

/** Opens a view, leaves it for an album and waits until that is loaded. */
async function leave(view: View) {
  browse().open(view);
  await flush();
  keepPlace(view, { offset: 300, row: 6 });
  const left = leaveView(view);
  browse().open(elsewhere);
  await flush();
  expect(rows()).toEqual(["x"]);
  vi.mocked(library.tracks).mockClear();
  return left;
}

describe("a view that was left", () => {
  beforeEach(() => {
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(20)));
    vi.mocked(library.albumTracks).mockResolvedValue([track("x")]);
  });

  it("comes back with its rows and its place without reading anything", async () => {
    const left = await leave(all);
    returnTo(left);
    expect(browse().view).toBe(all);
    expect(browse().start).toEqual({ offset: 300, row: 6 });
    expect(rows()).toHaveLength(20);
    expect(library.tracks).not.toHaveBeenCalled();
  });

  it("is read again in place when the library changed since then", async () => {
    const left = await leave(all);
    libraryChanged();
    const page = deferred<ReturnType<typeof tracks>>();
    vi.mocked(library.tracks).mockReturnValue(page.promise);
    returnTo(left);
    expect(rows()).toHaveLength(20);
    page.resolve(tracks(21));
    await flush();
    expect(rows()).toHaveLength(21);
  });

  it("is read again when it was left while its rows were on their way", async () => {
    const page = deferred<ReturnType<typeof tracks>>();
    vi.mocked(library.tracks).mockReturnValueOnce(page.promise);
    browse().open(all);
    const left = leaveView(all);
    browse().open(elsewhere);
    page.resolve(tracks(3));
    await flush();
    expect(rows()).toEqual(["x"]);
    returnTo(left);
    await flush();
    expect(rows()).toHaveLength(20);
  });

  it("does not take the place of a list that is still on the screen for its own", () => {
    browse().open(elsewhere);
    keepPlace(all, { offset: 900, row: 16 });
    expect(leaveView(elsewhere).place).toEqual({ offset: 0, row: 0 });
  });

  it("follows a playlist that was renamed, and gives way to all tracks when it was deleted", async () => {
    const pages = pagesOf(entries([track("a")]));
    vi.mocked(playlists.tracks).mockImplementation((_, limit, offset) => pages(limit, offset));
    await usePlaylists.getState().open(pagesOf([playlist("pl1", { name: "Before" })]));
    const left = await leave({ kind: "playlist", playlist: playlist("pl1", { name: "Before" }) });
    usePlaylists.getState().edit((cards) => cards.map((card) => ({ ...card, name: "After" })));
    returnTo(left);
    expect(browse().view).toMatchObject({ kind: "playlist", playlist: { name: "After" } });
    expect(rows()).toEqual(["a"]);

    usePlaylists.getState().edit(() => []);
    returnTo(left);
    await flush();
    expect(browse().view).toEqual(all);
    expect(rows()).toHaveLength(20);
  });

  it("comes back as a group with the number of tracks it has by now", async () => {
    vi.mocked(library.groupTracks).mockResolvedValue([track("a")]);
    const left = await leave({ kind: "noArtist", trackCount: 1 });
    useGroups.setState({ counts: { noAlbum: 0, noArtist: 2 } });
    returnTo(left);
    expect(browse().view).toEqual({ kind: "noArtist", trackCount: 2 });
    expect(rows()).toEqual(["a"]);
  });
});
