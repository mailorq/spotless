// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { library, listenToLibrary } from "./library";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const invokeMock = vi.mocked(invoke);

describe("library commands", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue([]);
  });

  it("asks for pages with the names the Rust commands take", async () => {
    await library.tracks(500, 1000);
    await library.tracksById(["t-2", "t-1"]);
    await library.albums(50, 0);
    await library.artists(50, 50);
    await library.albumTracks("al-1", 500, 0);
    await library.artistTracks("ar-1", 500, 500);
    await library.search("blue train", 24);
    await library.searchTracks("blue train", 500, 1000);
    await library.groups();
    await library.groupTracks("noArtist", 500, 500);
    await library.trackFacts("t-1");
    expect(invokeMock.mock.calls).toEqual([
      ["library_tracks", { limit: 500, offset: 1000 }],
      ["library_tracks_by_id", { trackIds: ["t-2", "t-1"] }],
      ["library_albums", { limit: 50, offset: 0 }],
      ["library_artists", { limit: 50, offset: 50 }],
      ["library_album_tracks", { album: "al-1", limit: 500, offset: 0 }],
      ["library_artist_tracks", { artist: "ar-1", limit: 500, offset: 500 }],
      ["library_search", { query: "blue train", limit: 24 }],
      ["library_search_tracks", { query: "blue train", limit: 500, offset: 1000 }],
      ["library_groups", undefined],
      ["library_group_tracks", { group: "noArtist", limit: 500, offset: 500 }],
      ["library_track_details", { track: "t-1" }],
    ]);
  });

  it("turns rejections into error codes", async () => {
    invokeMock.mockRejectedValueOnce("invalidInput");
    await expect(library.albums(501, 0)).rejects.toBe("invalidInput");
    invokeMock.mockRejectedValueOnce(new Error("not allowed"));
    await expect(library.artists(1, 0)).rejects.toBe("playerUnavailable");
  });
});

describe("library events", () => {
  it("calls back on every change and stops listening on request", async () => {
    let handler: ((event: { payload: unknown }) => void) | undefined;
    const stop = vi.fn();
    vi.mocked(listen).mockImplementation(async (name, callback) => {
      expect(name).toBe("library://changed");
      handler = callback as (event: { payload: unknown }) => void;
      return stop;
    });
    const onChanged = vi.fn();
    const unlisten = await listenToLibrary(onChanged);
    handler?.({ payload: null });
    handler?.({ payload: null });
    expect(onChanged).toHaveBeenCalledTimes(2);
    unlisten();
    expect(stop).toHaveBeenCalledOnce();
  });
});
