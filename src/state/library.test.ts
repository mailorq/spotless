// SPDX-License-Identifier: GPL-3.0-or-later
import { library, type TrackSummary } from "../ipc/player";
import { FIRST_PAGE, useLibraryStore } from "./library";

vi.mock("../ipc/player", () => ({ library: { tracks: vi.fn() } }));

const tracksMock = vi.mocked(library.tracks);

const track: TrackSummary = {
  id: "t1",
  title: "Song",
  artists: ["Artist"],
  album: null,
  durationMs: 1000,
  container: "flac",
  codec: "flac",
  bitrateKbps: null,
  sampleRateHz: 44100,
  lossless: true,
};

describe("library store", () => {
  it("loads the first page and indexes it by id", async () => {
    tracksMock.mockResolvedValue([track]);
    await useLibraryStore.getState().load();
    expect(tracksMock).toHaveBeenCalledWith(FIRST_PAGE, 0);
    const state = useLibraryStore.getState();
    expect(state.status).toBe("ready");
    expect(state.byId.get("t1")).toEqual(track);
  });

  it("reports an unavailable library", async () => {
    tracksMock.mockRejectedValue("libraryUnavailable");
    await useLibraryStore.getState().load();
    expect(useLibraryStore.getState().status).toBe("unavailable");
    expect(useLibraryStore.getState().problem).toBe("other");
    expect(useLibraryStore.getState().tracks).toEqual([]);
  });

  it("tells a library held by another window from one written by a newer version", async () => {
    tracksMock.mockRejectedValue("libraryLocked");
    await useLibraryStore.getState().load();
    expect(useLibraryStore.getState().problem).toBe("locked");
    tracksMock.mockRejectedValue("libraryTooNew");
    await useLibraryStore.getState().load();
    expect(useLibraryStore.getState().problem).toBe("tooNew");
    tracksMock.mockResolvedValue([track]);
    await useLibraryStore.getState().load();
    expect(useLibraryStore.getState().problem).toBeNull();
  });
});
