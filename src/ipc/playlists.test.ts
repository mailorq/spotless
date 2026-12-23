// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { playlists } from "./playlists";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

describe("playlist commands", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("calls the Rust commands with the names they take", async () => {
    await playlists.list(500, 0);
    await playlists.tracks("pl-1", 500, 1000);
    await playlists.create("Road", []);
    await playlists.rename("pl-1", "Night");
    await playlists.delete("pl-1");
    await playlists.add("pl-1", ["a", "b"], "ask");
    await playlists.remove("pl-1", [4, 7]);
    await playlists.move("pl-1", [4, 7], 9);
    await playlists.move("pl-1", [4], null);
    await playlists.chooseCover("pl-1");
    await playlists.removeCover("pl-1");
    expect(invokeMock.mock.calls).toEqual([
      ["playlist_list", { limit: 500, offset: 0 }],
      ["playlist_tracks", { playlist: "pl-1", limit: 500, offset: 1000 }],
      ["playlist_create", { name: "Road", trackIds: [] }],
      ["playlist_rename", { playlist: "pl-1", name: "Night" }],
      ["playlist_delete", { playlist: "pl-1" }],
      ["playlist_add", { playlist: "pl-1", trackIds: ["a", "b"], duplicates: "ask" }],
      ["playlist_remove", { playlist: "pl-1", items: [4, 7] }],
      ["playlist_move", { playlist: "pl-1", items: [4, 7], before: 9 }],
      ["playlist_move", { playlist: "pl-1", items: [4], before: null }],
      ["playlist_choose_cover", { playlist: "pl-1" }],
      ["playlist_remove_cover", { playlist: "pl-1" }],
    ]);
  });

  it("passes the error codes of playlists through", async () => {
    for (const code of ["playlistMissing", "listChanged", "playlistFull", "playlistName", "noSpace", "storageFailed"]) {
      invokeMock.mockRejectedValueOnce(code);
      await expect(playlists.create("Road", [])).rejects.toBe(code);
    }
    invokeMock.mockRejectedValueOnce("pictureRefused");
    await expect(playlists.chooseCover("pl-1")).rejects.toBe("pictureRefused");
  });
});
