// SPDX-License-Identifier: GPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { commandError } from "./invoke";
import { listenToPlayer, player } from "./player";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const invokeMock = vi.mocked(invoke);
const listenMock = vi.mocked(listen);

describe("player commands", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it("calls the Rust commands with camelCase arguments", async () => {
    await player.playTracks(["a", "b"], 1);
    await player.move(7, 2);
    expect(invokeMock).toHaveBeenCalledWith("player_play_tracks", { trackIds: ["a", "b"], start: 1 });
    expect(invokeMock).toHaveBeenCalledWith("player_move", { entryId: 7, to: 2 });
  });

  it("plays a list by its kind and id, from a track or from the start", async () => {
    await player.playList({ kind: "playlist", id: "pl-1" }, { position: 7, trackId: "a" });
    await player.playList({ kind: "all" }, null);
    await player.playList({ kind: "noAlbum" }, null);
    expect(invokeMock.mock.calls).toEqual([
      ["player_play_list", { source: { kind: "playlist", id: "pl-1" }, from: { position: 7, trackId: "a" } }],
      ["player_play_list", { source: { kind: "all" }, from: null }],
      ["player_play_list", { source: { kind: "noAlbum" }, from: null }],
    ]);
    invokeMock.mockRejectedValueOnce("listChanged");
    await expect(player.playList({ kind: "all" }, null)).rejects.toBe("listChanged");
  });

  it("clamps volume and seek values before sending them", async () => {
    await player.setVolume(3);
    await player.setVolume(-1);
    await player.seek(-50);
    await player.seek(1234.6);
    expect(invokeMock.mock.calls).toEqual([
      ["player_set_volume", { level: 1 }],
      ["player_set_volume", { level: 0 }],
      ["player_seek", { positionMs: 0 }],
      ["player_seek", { positionMs: 1235 }],
    ]);
  });

  it("turns rejections into stable error codes", async () => {
    invokeMock.mockRejectedValueOnce("libraryUnavailable");
    await expect(player.next()).rejects.toBe("libraryUnavailable");
    invokeMock.mockRejectedValueOnce(new Error("Command player_next not allowed by ACL"));
    await expect(player.next()).rejects.toBe("playerUnavailable");
  });

  it("only accepts known error codes", () => {
    expect(commandError("invalidInput")).toBe("invalidInput");
    expect(commandError("libraryLocked")).toBe("libraryLocked");
    expect(commandError("libraryTooNew")).toBe("libraryTooNew");
    for (const code of ["importUnavailable", "importRunning", "folderUnavailable", "scanCancelled"]) {
      expect(commandError(code)).toBe(code);
    }
    expect(commandError("<script>")).toBe("playerUnavailable");
    expect(commandError(undefined)).toBe("playerUnavailable");
  });
});

describe("player events", () => {
  it("routes each event to its listener and removes all listeners at once", async () => {
    const handlers = new Map<string, (event: { payload: unknown }) => void>();
    const stops: Array<ReturnType<typeof vi.fn>> = [];
    listenMock.mockImplementation(async (name, handler) => {
      handlers.set(name, handler as (event: { payload: unknown }) => void);
      const stop = vi.fn();
      stops.push(stop);
      return stop;
    });
    const onState = vi.fn();
    const onQueue = vi.fn();
    const onPosition = vi.fn();
    const unlisten = await listenToPlayer({ onState, onQueue, onPosition });

    handlers.get("player://position")?.({ payload: { positionMs: 5, durationMs: 10 } });
    handlers.get("player://state")?.({ payload: { status: "paused" } });
    expect(onPosition).toHaveBeenCalledWith({ positionMs: 5, durationMs: 10 });
    expect(onState).toHaveBeenCalledWith({ status: "paused" });
    expect(onQueue).not.toHaveBeenCalled();

    unlisten();
    expect(stops).toHaveLength(3);
    stops.forEach((stop) => expect(stop).toHaveBeenCalledOnce());
  });

  it("removes the listeners that were set up when another one fails", async () => {
    const stops: Array<ReturnType<typeof vi.fn>> = [];
    listenMock.mockImplementation(async (name) => {
      if (name === "player://queue") {
        throw new Error("denied");
      }
      const stop = vi.fn();
      stops.push(stop);
      return stop;
    });
    await expect(listenToPlayer({ onState: vi.fn(), onQueue: vi.fn(), onPosition: vi.fn() })).rejects.toThrow("denied");
    expect(stops).toHaveLength(2);
    stops.forEach((stop) => expect(stop).toHaveBeenCalledOnce());
  });
});
