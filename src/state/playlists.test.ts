// SPDX-License-Identifier: GPL-3.0-or-later
import { library } from "../ipc/library";
import { type PlaylistCard, type PlaylistEntry, playlists } from "../ipc/playlists";
import { installer } from "../ipc/tools";
import { deferred, entries, pagesOf, playlist, track, tracks } from "../test-fixtures";
import { useBrowseStore, useTrackList } from "./browse";
import { changesSettled } from "./changes";
import { useAlbums, useArtists, usePlaylists } from "./library";
import { useNoticeStore } from "./notices";
import {
  addToPlaylist,
  choosePlaylistCover,
  createPlaylist,
  deletePlaylist,
  moveInPlaylist,
  removeFromPlaylist,
  removePlaylistCover,
  renamePlaylist,
} from "./playlists";
import { useToolsStore } from "./tools";

vi.mock("../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albums: vi.fn(), artists: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn() },
  listenToLibrary: vi.fn(),
}));
vi.mock("../ipc/playlists", () => ({
  MAX_PLAYLIST_TRACKS: 1000,
  playlists: {
    list: vi.fn(),
    tracks: vi.fn(),
    create: vi.fn(),
    rename: vi.fn(),
    delete: vi.fn(),
    add: vi.fn(),
    remove: vi.fn(),
    move: vi.fn(),
    chooseCover: vi.fn(),
    removeCover: vi.fn(),
  },
}));
vi.mock("../ipc/tools", () => ({ installer: { status: vi.fn() }, listenToTools: vi.fn() }));

/** What the backend holds: the playlists and the entries of the open one, `pl1`. */
let cards: PlaylistCard[];
let stored: PlaylistEntry[];

const rows = () => useTrackList.getState().items;
const shown = () => rows().map((row) => row.track.id).join(" ");
const names = () => usePlaylists.getState().items.map((card) => `${card.name} ${card.trackCount}`);
const view = () => useBrowseStore.getState().view;
const notice = () => useNoticeStore.getState().notice;

/** Lets the changes be answered and the reads that follow them finish. */
async function idle() {
  await changesSettled();
  await new Promise((resolve) => setTimeout(resolve, 0));
  await vi.waitFor(() => {
    expect(changesSettled()).toBeNull();
    expect(useTrackList.getState().loading).toBe(false);
    expect(usePlaylists.getState().loading).toBe(false);
  });
}

async function openWith(items: PlaylistEntry[]) {
  stored = items;
  cards = [playlist("pl1", { trackCount: items.length }), playlist("pl2")];
  await usePlaylists.getState().open(playlists.list);
  useBrowseStore.getState().open({ kind: "playlist", playlist: cards[0]! });
  await idle();
}

function storedMove(items: readonly number[], before: number | null) {
  const block = stored.filter((entry) => items.includes(entry.item));
  const rest = stored.filter((entry) => !items.includes(entry.item));
  const at = before === null ? rest.length : rest.findIndex((entry) => entry.item === before);
  stored = [...rest.slice(0, at), ...block, ...rest.slice(at)];
}

describe("playlist changes", () => {
  beforeEach(async () => {
    vi.resetAllMocks();
    useNoticeStore.setState({ notice: null });
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(2)));
    vi.mocked(library.albums).mockImplementation(pagesOf([]));
    vi.mocked(library.artists).mockImplementation(pagesOf([]));
    useAlbums.setState({ source: library.albums });
    useArtists.setState({ source: library.artists });
    vi.mocked(playlists.list).mockImplementation(async (limit, offset) => cards.slice(offset, offset + limit));
    vi.mocked(playlists.tracks).mockImplementation(async (_, limit, offset) => stored.slice(offset, offset + limit));
    vi.mocked(playlists.move).mockImplementation(async (_, items, before) => {
      storedMove(items, before);
      return null;
    });
    vi.mocked(playlists.remove).mockImplementation(async (_, items) => {
      stored = stored.filter((entry) => !items.includes(entry.item));
      return null;
    });
    await openWith(entries(["a", "b", "c", "d"].map((id) => track(id))));
  });

  it("puts a new playlist at the end of the list", async () => {
    vi.mocked(playlists.create).mockResolvedValue(playlist("pl3", { name: "Road", trackCount: 2 }));
    await expect(createPlaylist("Road", ["a", "b"])).resolves.toMatchObject({ id: "pl3" });
    expect(playlists.create).toHaveBeenCalledWith("Road", ["a", "b"]);
    expect(names()).toEqual(["Playlist pl1 4", "Playlist pl2 3", "Road 2"]);
  });

  it("leaves a new playlist to the last page while pages are left", async () => {
    cards = Array.from({ length: 501 }, (_, index) => playlist(`p${index}`));
    await usePlaylists.getState().open(playlists.list);
    vi.mocked(playlists.create).mockImplementation(async (name) => {
      const created = playlist("new", { name });
      cards.push(created);
      return created;
    });
    await createPlaylist("Road", []);
    expect(usePlaylists.getState().items).toHaveLength(500);
    await usePlaylists.getState().loadAll();
    expect(usePlaylists.getState().items.filter((card) => card.id === "new")).toHaveLength(1);
    expect(usePlaylists.getState().items).toHaveLength(502);
  });

  it("renames in the list and in the open view and keeps a count that is newer than the answer", async () => {
    const answer = deferred<PlaylistCard>();
    vi.mocked(playlists.rename).mockReturnValue(answer.promise);
    const renaming = renamePlaylist("pl1", " Night ");
    void removeFromPlaylist("pl1", [rows()[0]!]);
    answer.resolve(playlist("pl1", { name: "Night", trackCount: 4 }));
    await renaming;
    expect(names()[0]).toBe("Night 3");
    expect(view()).toMatchObject({ playlist: { name: "Night", trackCount: 3 } });
    await idle();
    expect(shown()).toBe("b c d");
  });

  it("opens all tracks when the open playlist is deleted, and only then", async () => {
    vi.mocked(playlists.delete).mockResolvedValue(null);
    await deletePlaylist("pl2");
    expect(view()).toMatchObject({ kind: "playlist", playlist: { id: "pl1" } });
    await deletePlaylist("pl1");
    expect(names()).toEqual([]);
    expect(view()).toEqual({ kind: "all" });
    await idle();
    expect(shown()).toBe("t0 t1");
  });

  it("takes a playlist that is gone already for deleted, and keeps it when deleting fails", async () => {
    vi.mocked(playlists.delete).mockRejectedValueOnce("playlistMissing");
    await deletePlaylist("pl2");
    expect(names()).toEqual(["Playlist pl1 4"]);
    vi.mocked(playlists.delete).mockRejectedValueOnce("storageFailed");
    await expect(deletePlaylist("pl1")).rejects.toBe("storageFailed");
    expect(names()).toEqual(["Playlist pl1 4"]);
    expect(view().kind).toBe("playlist");
  });

  it("adds to the open playlist: the rows and both counts follow", async () => {
    vi.mocked(playlists.add).mockImplementation(async (_, ids) => {
      ids.forEach((id, index) => stored.push({ item: 10 + index, track: track(id) }));
      return { added: ids.length, duplicates: 0 };
    });
    await addToPlaylist("pl1", ["x", "a"], "add");
    expect(names()[0]).toBe("Playlist pl1 6");
    expect(view()).toMatchObject({ playlist: { trackCount: 6 } });
    await idle();
    expect(shown()).toBe("a b c d x a");
    expect(playlists.tracks).toHaveBeenLastCalledWith("pl1", 500, 4);
  });

  it("changes nothing when the backend only asks about duplicates", async () => {
    vi.mocked(playlists.add).mockResolvedValue({ added: 0, duplicates: 1 });
    await expect(addToPlaylist("pl1", ["a"], "ask")).resolves.toEqual({ added: 0, duplicates: 1 });
    expect(names()[0]).toBe("Playlist pl1 4");
    expect(playlists.tracks).toHaveBeenCalledTimes(1);
  });

  it("does not count added tracks twice when the list was being loaded meanwhile", async () => {
    const old = deferred<PlaylistCard[]>();
    vi.mocked(playlists.list).mockReturnValueOnce(old.promise);
    void usePlaylists.getState().refresh();
    const answer = deferred<{ added: number; duplicates: number }>();
    vi.mocked(playlists.add).mockReturnValue(answer.promise);
    const adding = addToPlaylist("pl1", ["x"], "ask");
    // Written already, so the list that comes first counts the new track.
    cards = [playlist("pl1", { trackCount: 5 }), cards[1]!];
    old.resolve(cards);
    await new Promise((resolve) => setTimeout(resolve, 0));
    answer.resolve({ added: 1, duplicates: 0 });
    await adding;
    await idle();
    expect(names()[0]).toBe("Playlist pl1 5");
  });

  it("shows the stored order when a row was moved to the end before the added ones came", async () => {
    const written = deferred<null>();
    vi.mocked(playlists.add).mockImplementationOnce(async () => {
      await written.promise;
      stored = [...stored, { item: 10, track: track("x") }, { item: 11, track: track("y") }];
      return { added: 2, duplicates: 0 };
    });
    void addToPlaylist("pl1", ["x", "y"], "add");
    void moveInPlaylist("pl1", [rows()[1]!], { before: null });
    written.resolve(null);
    await idle();
    expect(stored.map((entry) => entry.track.id).join(" ")).toBe("a c d x y b");
    expect(shown()).toBe("a c d x y b");
  });

  it("shows the stored count in the open view when a change follows one that was refused", async () => {
    vi.mocked(playlists.remove).mockRejectedValueOnce("storageFailed");
    vi.mocked(playlists.add).mockImplementationOnce(async () => {
      stored = [...stored, { item: 10, track: track("x") }];
      cards = [{ ...cards[0]!, trackCount: 5 }, cards[1]!];
      return { added: 1, duplicates: 0 };
    });
    void removeFromPlaylist("pl1", rows().slice(0, 2));
    void addToPlaylist("pl1", ["x"], "add");
    await idle();
    expect(names()[0]).toBe("Playlist pl1 5");
    expect(view()).toMatchObject({ playlist: { trackCount: 5 } });
  });

  it("removes one copy of a track that is there twice", async () => {
    await openWith(entries(["a", "b", "a"].map((id) => track(id))));
    const removing = removeFromPlaylist("pl1", [rows()[2]!]);
    expect(shown()).toBe("a b");
    expect(view()).toMatchObject({ playlist: { trackCount: 2 } });
    await removing;
    expect(playlists.remove).toHaveBeenCalledWith("pl1", [3]);
    expect(shown()).toBe("a b");
  });

  it("brings removed rows back when they could not be removed", async () => {
    vi.mocked(playlists.remove).mockRejectedValueOnce("storageFailed");
    void removeFromPlaylist("pl1", rows().slice(0, 2));
    expect(shown()).toBe("c d");
    await idle();
    expect(shown()).toBe("a b c d");
    expect(names()[0]).toBe("Playlist pl1 4");
    expect(notice()).toMatchObject({ error: "storageFailed" });
  });

  it("shows a move at once and names the row it goes before", async () => {
    const [a, , c, d] = rows();
    void moveInPlaylist("pl1", [c!, d!], { before: a! });
    expect(shown()).toBe("c d a b");
    await idle();
    expect(playlists.move).toHaveBeenLastCalledWith("pl1", [3, 4], 1);
    void moveInPlaylist("pl1", [c!], { before: null });
    expect(shown()).toBe("d a b c");
    await idle();
    expect(playlists.move).toHaveBeenLastCalledWith("pl1", [3], null);
    expect(stored.map((entry) => entry.item)).toEqual([4, 1, 2, 3]);
  });

  it("puts a move that failed right again", async () => {
    vi.mocked(playlists.move).mockRejectedValueOnce("storageFailed");
    const [a, b] = rows();
    void moveInPlaylist("pl1", [b!], { before: a! });
    expect(shown()).toBe("b a c d");
    await idle();
    expect(shown()).toBe("a b c d");
    expect(notice()).toMatchObject({ error: "storageFailed" });
  });

  it("sends changes one after another, whatever the answers take", async () => {
    const sent: string[] = [];
    const answer = deferred<null>();
    vi.mocked(playlists.move).mockImplementationOnce((_, items) => {
      sent.push(`move ${items}`);
      return answer.promise;
    });
    vi.mocked(playlists.remove).mockImplementation(async (_, items) => {
      sent.push(`remove ${items}`);
      return null;
    });
    vi.mocked(playlists.rename).mockImplementation(async (id, name) => {
      sent.push("rename");
      return playlist(id, { name });
    });
    const [a, b] = rows();
    void moveInPlaylist("pl1", [b!], { before: a! });
    void removeFromPlaylist("pl1", [a!]);
    const renaming = renamePlaylist("pl2", "Other");
    await new Promise((resolve) => setTimeout(resolve, 5));
    expect(sent).toEqual(["move 2"]);
    answer.resolve(null);
    await renaming;
    expect(sent).toEqual(["move 2", "remove 1", "rename"]);
  });

  it("sends only the last of the moves that wait, and none across another change", async () => {
    const answer = deferred<null>();
    vi.mocked(playlists.move).mockImplementationOnce(() => answer.promise);
    const [a, b, c, d] = rows();
    void moveInPlaylist("pl1", [d!], { before: c! });
    await Promise.resolve();
    await Promise.resolve();
    void moveInPlaylist("pl1", [d!], { before: b! });
    void moveInPlaylist("pl1", [d!], { before: a! });
    void removeFromPlaylist("pl1", [b!]);
    void moveInPlaylist("pl1", [d!], { before: null });
    expect(shown()).toBe("a c d");
    answer.resolve(null);
    await idle();
    expect(vi.mocked(playlists.move).mock.calls).toEqual([
      ["pl1", [4], 3],
      ["pl1", [4], 1],
      ["pl1", [4], null],
    ]);
    expect(stored.map((entry) => entry.track.id).join(" ")).toBe("a c d");
  });

  it("does not let a page or a list asked for before a change overwrite it", async () => {
    await openWith(entries(tracks(700)));
    const page = deferred<PlaylistEntry[]>();
    vi.mocked(playlists.tracks).mockReturnValueOnce(page.promise);
    void useTrackList.getState().loadMore();
    void removeFromPlaylist("pl1", rows().slice(0, 2));
    await new Promise((resolve) => setTimeout(resolve, 0));
    // The page of the old offset, read after the removal, skips two rows.
    page.resolve(stored.slice(500));
    await idle();
    await useTrackList.getState().loadAll();
    expect(rows().map((row) => row.item)).toEqual(stored.map((entry) => entry.item));
    expect(rows()).toHaveLength(698);

    const old = deferred<PlaylistEntry[]>();
    vi.mocked(playlists.tracks).mockReturnValueOnce(old.promise);
    void useTrackList.getState().refresh();
    const before = stored.slice(0, 500);
    void moveInPlaylist("pl1", [rows()[499]!], { before: rows()[0]! });
    old.resolve(before);
    await idle();
    expect(rows().map((row) => row.item)).toEqual(stored.map((entry) => entry.item));
    expect(rows()[0]?.item).toBe(502);
  });

  it("closes a playlist that is gone and says so", async () => {
    vi.mocked(playlists.move).mockRejectedValueOnce("playlistMissing");
    cards = [playlist("pl2")];
    const [a, b] = rows();
    void moveInPlaylist("pl1", [b!], { before: a! });
    await idle();
    expect(view()).toEqual({ kind: "all" });
    expect(names()).toEqual(["Playlist pl2 3"]);
    expect(notice()).toMatchObject({ error: "playlistMissing" });
  });

  it("closes a playlist whose tracks are asked for after it is gone", async () => {
    vi.mocked(playlists.tracks).mockRejectedValue("playlistMissing");
    cards = cards.slice(1);
    useBrowseStore.getState().open({ kind: "playlist", playlist: playlist("pl1") });
    await idle();
    expect(view()).toEqual({ kind: "all" });
    expect(names()).toEqual(["Playlist pl2 3"]);
    expect(notice()).toMatchObject({ error: "playlistMissing" });
  });

  it("loads the lists again when the backend says they changed", async () => {
    stored = entries(["a", "c"].map((id) => track(id)));
    vi.mocked(playlists.add).mockRejectedValueOnce("listChanged");
    await expect(addToPlaylist("pl1", ["b"], "ask")).rejects.toBe("listChanged");
    await idle();
    expect(shown()).toBe("a c");
    expect(library.albums).toHaveBeenCalled();
  });

  it("refuses more tracks than a playlist holds without asking the backend", async () => {
    const ids = tracks(1001).map(({ id }) => id);
    await expect(addToPlaylist("pl1", ids, "ask")).rejects.toBe("playlistFull");
    await expect(createPlaylist("Everything", ids)).rejects.toBe("playlistFull");
    expect(playlists.add).not.toHaveBeenCalled();
    expect(playlists.create).not.toHaveBeenCalled();
  });

  it("leaves the lists alone when a playlist is full", async () => {
    vi.mocked(playlists.add).mockRejectedValueOnce("playlistFull");
    await expect(addToPlaylist("pl1", ["b"], "ask")).rejects.toBe("playlistFull");
    await idle();
    expect(playlists.tracks).toHaveBeenCalledTimes(1);
    expect(notice()).toBeNull();
  });
});

describe("the cover of a playlist", () => {
  /** Chosen for `pl1`; the backend answers with that of the first track while there is none. */
  let chosen: string | null;
  const answered = (id: string) => cards.find((card) => card.id === id)!;
  const firstCard = () => usePlaylists.getState().items[0];
  const covers = () => usePlaylists.getState().items.map((card) => card.cover);
  const openCover = () => {
    const now = view();
    return now.kind === "playlist" ? now.playlist.cover : undefined;
  };
  const withCover = (id: string) => track(id, { cover: `cover-${id}` });

  beforeEach(async () => {
    vi.resetAllMocks();
    useNoticeStore.setState({ notice: null });
    useToolsStore.setState({ state: "ready", offer: null, visible: false, phase: { step: "offer" } });
    chosen = null;
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(2)));
    vi.mocked(playlists.list).mockImplementation(async (limit, offset) => {
      const cover = chosen ?? stored[0]?.track.cover ?? null;
      cards = cards.map((card) => (card.id === "pl1" ? { ...card, cover, ownCover: chosen !== null } : card));
      return cards.slice(offset, offset + limit);
    });
    vi.mocked(playlists.tracks).mockImplementation(async (_, limit, offset) => stored.slice(offset, offset + limit));
    vi.mocked(playlists.move).mockImplementation(async (_, items, before) => {
      storedMove(items, before);
      return null;
    });
    vi.mocked(playlists.remove).mockImplementation(async (_, items) => {
      stored = stored.filter((entry) => !items.includes(entry.item));
      return null;
    });
    vi.mocked(playlists.chooseCover).mockImplementation(async (id) => {
      chosen = "picked";
      return { ...answered(id), cover: chosen, ownCover: true };
    });
    vi.mocked(playlists.removeCover).mockImplementation(async (id) => {
      chosen = null;
      return { ...answered(id), cover: stored[0]?.track.cover ?? null, ownCover: false };
    });
    await openWith(entries(["a", "b", "c"].map(withCover)));
  });

  it("follows the first track at once when rows are moved or removed", async () => {
    expect(openCover()).toBe("cover-a");
    const [a, b] = rows();
    void moveInPlaylist("pl1", [b!], { before: a! });
    expect(openCover()).toBe("cover-b");
    expect(covers()[0]).toBe("cover-b");
    void removeFromPlaylist("pl1", rows().slice(0, 2));
    expect(openCover()).toBe("cover-c");
    void removeFromPlaylist("pl1", rows());
    expect(openCover()).toBeNull();
    expect(covers()[0]).toBeNull();
    await idle();
    expect(covers()[0]).toBeNull();
  });

  it("comes back with the rows when they could not be removed", async () => {
    vi.mocked(playlists.remove).mockRejectedValueOnce("storageFailed");
    void removeFromPlaylist("pl1", [rows()[0]!]);
    expect(openCover()).toBe("cover-b");
    await idle();
    expect(openCover()).toBe("cover-a");
    expect(covers()[0]).toBe("cover-a");
  });

  it("waits for the rows that follow when every loaded one is removed", async () => {
    await openWith(entries(tracks(501).map(({ id }) => withCover(id))));
    void removeFromPlaylist("pl1", rows());
    expect(openCover()).toBe("cover-t0");
    await idle();
    expect(openCover()).toBe("cover-t500");
    expect(covers()[0]).toBe("cover-t500");
  });

  it("appears with the first tracks of an empty playlist, open or not", async () => {
    await openWith([]);
    expect(openCover()).toBeNull();
    vi.mocked(playlists.add).mockImplementation(async (_, ids) => {
      stored = entries(ids.map(withCover));
      return { added: ids.length, skipped: 0 } as never;
    });
    await addToPlaylist("pl1", ["b"], "ask");
    await idle();
    expect(openCover()).toBe("cover-b");

    await openWith([]);
    useBrowseStore.getState().open({ kind: "all" });
    await addToPlaylist("pl1", ["c"], "ask");
    await idle();
    expect(covers()[0]).toBe("cover-c");
  });

  it("stays when the user chose it, whatever the first track is", async () => {
    await expect(choosePlaylistCover("pl1")).resolves.toMatchObject({ cover: "picked" });
    expect(openCover()).toBe("picked");
    expect(firstCard()).toMatchObject({ cover: "picked", ownCover: true });
    void removeFromPlaylist("pl1", [rows()[0]!]);
    expect(openCover()).toBe("picked");
    await idle();
    expect(openCover()).toBe("picked");
  });

  it("is that of the first row on the screen again after it was removed", async () => {
    await choosePlaylistCover("pl1");
    const removed = removePlaylistCover("pl1");
    const [a, b] = rows();
    // Shown before the answer, which was given for the order before the move.
    void moveInPlaylist("pl1", [b!], { before: a! });
    await expect(removed).resolves.toMatchObject({ cover: "cover-a" });
    expect(firstCard()).toMatchObject({ cover: "cover-b", ownCover: false });
    await idle();
    expect(openCover()).toBe("cover-b");
  });

  it("changes for a playlist that is not open, with the name and the count the list has", async () => {
    useBrowseStore.getState().open({ kind: "all" });
    const answer = deferred<PlaylistCard | null>();
    vi.mocked(playlists.chooseCover).mockReturnValueOnce(answer.promise);
    const choosing = choosePlaylistCover("pl1");
    cards = [{ ...answered("pl1"), name: "Night" }, playlist("pl2")];
    vi.mocked(playlists.rename).mockResolvedValue(answered("pl1"));
    // The file dialog is open, and the rest of the window still works.
    await renamePlaylist("pl1", "Night");
    chosen = "picked";
    answer.resolve(playlist("pl1", { name: "Before", trackCount: 9, cover: "picked", ownCover: true }));
    await choosing;
    expect(firstCard()).toEqual(playlist("pl1", { name: "Night", cover: "picked", ownCover: true }));
    await idle();
  });

  it("is changed one at a time", async () => {
    const answer = deferred<PlaylistCard | null>();
    vi.mocked(playlists.chooseCover).mockReturnValueOnce(answer.promise);
    const first = choosePlaylistCover("pl1");
    await expect(choosePlaylistCover("pl1")).resolves.toBeNull();
    await expect(choosePlaylistCover("pl2")).resolves.toBeNull();
    await expect(removePlaylistCover("pl1")).resolves.toBeNull();
    expect(playlists.chooseCover).toHaveBeenCalledOnce();
    expect(playlists.removeCover).not.toHaveBeenCalled();
    answer.resolve(null);
    await expect(first).resolves.toBeNull();
    expect(openCover()).toBe("cover-a");

    vi.mocked(playlists.chooseCover).mockRejectedValueOnce("noSpace");
    await choosePlaylistCover("pl1");
    await expect(choosePlaylistCover("pl1")).resolves.toMatchObject({ cover: "picked" });
  });

  it("does not bring a playlist back that was deleted before the answer", async () => {
    const answer = deferred<PlaylistCard | null>();
    vi.mocked(playlists.chooseCover).mockReturnValueOnce(answer.promise);
    vi.mocked(playlists.delete).mockResolvedValue(null);
    const choosing = choosePlaylistCover("pl1");
    await deletePlaylist("pl1");
    answer.resolve(playlist("pl1", { cover: "picked", ownCover: true }));
    await expect(choosing).resolves.toBeNull();
    expect(names()).toEqual(["Playlist pl2 3"]);
    expect(view()).toEqual({ kind: "all" });
    cards = cards.slice(1);
    await idle();
  });

  it("says why a picture was refused and leaves the cover as it is", async () => {
    for (const code of ["pictureRefused", "noSpace", "storageFailed"] as const) {
      vi.mocked(playlists.chooseCover).mockRejectedValueOnce(code);
      await expect(choosePlaylistCover("pl1")).resolves.toBeNull();
      expect(notice()).toMatchObject({ error: code });
      expect(openCover()).toBe("cover-a");
    }
    vi.mocked(playlists.removeCover).mockRejectedValueOnce("storageFailed");
    await removePlaylistCover("pl1");
    expect(notice()).toMatchObject({ error: "storageFailed" });
  });

  it("takes a playlist off the screen that turned out to be gone", async () => {
    vi.mocked(playlists.chooseCover).mockRejectedValueOnce("playlistMissing");
    cards = cards.slice(1);
    await choosePlaylistCover("pl1");
    await idle();
    expect(view()).toEqual({ kind: "all" });
    expect(names()).toEqual(["Playlist pl2 3"]);
    expect(notice()).toMatchObject({ error: "playlistMissing" });
  });

  it("leads to the installation of ffmpeg when that is missing, and says so where there is none", async () => {
    const offer = { source: "s", url: "u", downloadBytes: 1, installedBytes: 2, license: "l" };
    vi.mocked(playlists.chooseCover).mockRejectedValue("importUnavailable");
    vi.mocked(installer.status).mockResolvedValue({ state: "missing", offer });
    await choosePlaylistCover("pl1");
    expect(useToolsStore.getState().visible).toBe(true);
    expect(notice()).toBeNull();

    useToolsStore.setState({ visible: false });
    vi.mocked(installer.status).mockResolvedValue({ state: "unsupported", offer: null });
    useToolsStore.setState({ state: "unsupported", offer: null });
    await choosePlaylistCover("pl1");
    expect(useToolsStore.getState().visible).toBe(false);
    expect(notice()).toMatchObject({ error: "importUnavailable" });
  });
});
