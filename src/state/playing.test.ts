// SPDX-License-Identifier: GPL-3.0-or-later
import { library } from "../ipc/library";
import { player } from "../ipc/player";
import { playlists } from "../ipc/playlists";
import { album, artist, deferred, entries, listed, pagesOf, playlist, tracks } from "../test-fixtures";
import { useBrowseStore, useTrackList } from "./browse";
import { useNoticeStore } from "./notices";
import { enqueueRows, playRows, playRowsNext, playView, useQueueSource } from "./playing";
import { moveInPlaylist } from "./playlists";

vi.mock("../ipc/player", () => ({
  MAX_QUEUE: 5,
  player: { playList: vi.fn(), playTracks: vi.fn(), playNext: vi.fn(), enqueue: vi.fn() },
}));
vi.mock("../ipc/library", () => ({ MAX_PAGE: 500, library: { tracks: vi.fn() }, listenToLibrary: vi.fn() }));
vi.mock("../ipc/playlists", () => ({ playlists: { list: vi.fn(), tracks: vi.fn(), move: vi.fn() } }));

const view = { kind: "playlist", playlist: playlist("pl1") } as const;

describe("playing a list", () => {
  beforeEach(async () => {
    vi.resetAllMocks();
    useNoticeStore.setState({ notice: null });
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(1)));
    vi.mocked(playlists.tracks).mockResolvedValue(entries(tracks(3)));
    useBrowseStore.getState().open(view);
    await vi.waitFor(() => expect(useTrackList.getState().items).toHaveLength(3));
  });

  it("names the list and the row instead of the tracks that are loaded", async () => {
    await playView({ kind: "all" }, null);
    await playView({ kind: "album", album: album("al1") }, { position: 2, trackId: "x" });
    await playView({ kind: "artist", artist: artist("ar1") }, null);
    await playView(view, { position: 900, trackId: "y" });
    expect(vi.mocked(player.playList).mock.calls).toEqual([
      [{ kind: "all" }, null],
      [{ kind: "album", id: "al1" }, { position: 2, trackId: "x" }],
      [{ kind: "artist", id: "ar1" }, null],
      [{ kind: "playlist", id: "pl1" }, { position: 900, trackId: "y" }],
    ]);
  });

  it("remembers which list the queue came from, until other rows replace it", async () => {
    useQueueSource.setState({ key: null });
    await playView(view, null);
    expect(useQueueSource.getState().key).toBe("playlist:pl1");
    vi.mocked(player.playList).mockRejectedValueOnce("listChanged");
    await playView({ kind: "all" }, null);
    expect(useQueueSource.getState().key).toBe("playlist:pl1");
    vi.mocked(player.playTracks).mockResolvedValue(undefined);
    await playRows(useTrackList.getState().items);
    expect(useQueueSource.getState().key).toBeNull();
    expect(localStorage.getItem("spotless.queueSource")).toBeNull();
    await playView(view, null);
    expect(localStorage.getItem("spotless.queueSource")).toBe("playlist:pl1");
  });

  it("waits for a move that is not stored yet", async () => {
    const answer = deferred<null>();
    vi.mocked(playlists.move).mockReturnValue(answer.promise);
    const [a, b] = useTrackList.getState().items;
    void moveInPlaylist("pl1", [b!], { before: a! });
    const playing = playView(view, null);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(player.playList).not.toHaveBeenCalled();
    answer.resolve(null);
    await playing;
    expect(player.playList).toHaveBeenCalledOnce();
  });

  it("does not play a list that waited after something else was chosen", async () => {
    const answer = deferred<null>();
    vi.mocked(playlists.move).mockReturnValue(answer.promise);
    vi.mocked(player.playTracks).mockResolvedValue(undefined);
    const rows = useTrackList.getState().items;
    void moveInPlaylist("pl1", [rows[1]!], { before: rows[0]! });
    const first = playView(view, null);
    void playRows(rows.slice(1));
    answer.resolve(null);
    await first;
    expect(player.playTracks).toHaveBeenCalledOnce();
    expect(player.playList).not.toHaveBeenCalled();
  });

  it("loads the list again when the track is gone from it, and says so", async () => {
    vi.mocked(player.playList).mockRejectedValueOnce("listChanged");
    vi.mocked(playlists.tracks).mockResolvedValue(entries(tracks(2)));
    await playView(view, { position: 2, trackId: "t2" });
    expect(useNoticeStore.getState().notice).toMatchObject({ error: "listChanged" });
    await vi.waitFor(() => expect(useTrackList.getState().items).toHaveLength(2));
  });

  it("leaves a playlist that is gone", async () => {
    vi.mocked(player.playList).mockRejectedValueOnce("playlistMissing");
    await playView(view, null);
    expect(useNoticeStore.getState().notice).toMatchObject({ error: "playlistMissing" });
    expect(useBrowseStore.getState().view).toEqual({ kind: "all" });
  });

  it("plays, queues and puts next exactly the rows given, up to what a queue holds", async () => {
    for (const command of [player.playTracks, player.playNext, player.enqueue]) {
      vi.mocked(command).mockResolvedValue(undefined);
    }
    const rows = listed(tracks(8));
    await playRows([rows[1]!, rows[3]!]);
    expect(player.playTracks).toHaveBeenCalledWith(["t1", "t3"], 0);
    await playRowsNext([rows[2]!]);
    expect(player.playNext).toHaveBeenCalledWith(["t2"]);
    await enqueueRows(rows);
    expect(player.enqueue).toHaveBeenCalledWith(["t0", "t1", "t2", "t3", "t4"]);
  });

  it("says when the queue did not take the rows", async () => {
    vi.mocked(player.enqueue).mockRejectedValueOnce("invalidInput");
    await enqueueRows(listed(tracks(1)));
    expect(useNoticeStore.getState().notice).toMatchObject({ error: "invalidInput" });
  });

  it("leaves a missing player to the player bar", async () => {
    vi.mocked(player.playList).mockRejectedValueOnce("playerUnavailable");
    await playView(view, null);
    expect(useNoticeStore.getState().notice).toBeNull();
  });
});
