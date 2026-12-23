// SPDX-License-Identifier: GPL-3.0-or-later
import { listenToPlayer, player, type PlayerListeners, type PlayerState } from "../ipc/player";
import { connectPlayer, usePlayerStore, usePositionStore } from "./player";

vi.mock("../ipc/player", () => ({
  listenToPlayer: vi.fn(),
  player: { snapshot: vi.fn(), setVolume: vi.fn(), setRepeat: vi.fn(), setShuffle: vi.fn() },
}));

const listenMock = vi.mocked(listenToPlayer);
const snapshotMock = vi.mocked(player.snapshot);

const playing: PlayerState = {
  status: "playing",
  current: { entryId: 1, trackId: "t1" },
  durationMs: 1000,
  volume: 0.5,
  repeat: "off",
  shuffle: false,
  error: null,
};

describe("connectPlayer", () => {
  let listeners: PlayerListeners | undefined;

  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    vi.mocked(player.setVolume).mockResolvedValue();
    vi.mocked(player.setRepeat).mockResolvedValue();
    vi.mocked(player.setShuffle).mockResolvedValue();
    usePlayerStore.setState({ state: null, queue: null });
    usePositionStore.setState({ positionMs: 0, durationMs: null });
    listeners = undefined;
    listenMock.mockImplementation(async (given) => {
      listeners = given;
      return () => {};
    });
  });

  it("fills the stores from the snapshot when no event arrived yet", async () => {
    snapshotMock.mockResolvedValue({
      state: playing,
      queue: { current: playing.current, upcoming: [], upcomingTotal: 0 },
      position: { positionMs: 300, durationMs: 1000 },
    });
    await connectPlayer();
    expect(usePlayerStore.getState().state).toEqual(playing);
    expect(usePlayerStore.getState().queue?.upcomingTotal).toBe(0);
    expect(usePositionStore.getState().positionMs).toBe(300);
  });

  it("keeps events that arrived before the snapshot", async () => {
    snapshotMock.mockImplementation(async () => {
      listeners?.onState({ ...playing, status: "paused" });
      listeners?.onPosition({ positionMs: 900, durationMs: 1000 });
      return { state: playing, queue: null, position: { positionMs: 100, durationMs: 1000 } };
    });
    await connectPlayer();
    expect(usePlayerStore.getState().state?.status).toBe("paused");
    expect(usePositionStore.getState().positionMs).toBe(900);
  });

  it("stays usable when the snapshot fails", async () => {
    snapshotMock.mockRejectedValue("playerUnavailable");
    const unlisten = await connectPlayer();
    expect(typeof unlisten).toBe("function");
    listeners?.onState(playing);
    expect(usePlayerStore.getState().state).toEqual(playing);
  });

  describe("volume, repeat and shuffle", () => {
    const KEY = "spotless.player";
    const idle: PlayerState = { ...playing, status: "stopped", current: null, durationMs: null };
    const stored = () => JSON.parse(localStorage.getItem(KEY) ?? "null") as unknown;

    beforeEach(() => {
      snapshotMock.mockResolvedValue({ state: idle, queue: null, position: null });
    });

    it("are remembered when they change", async () => {
      await connectPlayer();
      listeners?.onState({ ...playing, volume: 0.3, repeat: "all", shuffle: true });
      expect(stored()).toEqual({ volume: 0.3, repeat: "all", shuffle: true });
      expect(player.setVolume).not.toHaveBeenCalled();
    });

    it("come back at the next start, and the defaults of the engine do not replace them", async () => {
      const last = { volume: 0.3, repeat: "one", shuffle: true };
      localStorage.setItem(KEY, JSON.stringify(last));
      snapshotMock.mockImplementation(async () => {
        listeners?.onState(idle);
        return { state: idle, queue: null, position: null };
      });
      await connectPlayer();
      expect(player.setVolume).toHaveBeenCalledWith(0.3);
      expect(player.setRepeat).toHaveBeenCalledWith("one");
      expect(player.setShuffle).toHaveBeenCalledWith(true);
      expect(stored()).toEqual(last);
    });

    it("are sent only where the engine differs", async () => {
      localStorage.setItem(KEY, JSON.stringify({ volume: 0, repeat: "off", shuffle: false }));
      await connectPlayer();
      expect(player.setVolume).toHaveBeenCalledWith(0);
      expect(player.setRepeat).not.toHaveBeenCalled();
      expect(player.setShuffle).not.toHaveBeenCalled();
    });

    it("stay at the defaults when the stored text is damaged", async () => {
      const damaged = ["{", "null", "[]", '{"volume":7,"repeat":"off","shuffle":false}', '{"volume":0.5,"repeat":"some","shuffle":false}'];
      for (const text of damaged) {
        localStorage.setItem(KEY, text);
        await connectPlayer();
      }
      expect(player.setVolume).not.toHaveBeenCalled();
      expect(player.setRepeat).not.toHaveBeenCalled();
      expect(player.setShuffle).not.toHaveBeenCalled();
    });

    it("are kept in the store when the engine refuses them", async () => {
      localStorage.setItem(KEY, JSON.stringify({ volume: 0.3, repeat: "off", shuffle: false }));
      vi.mocked(player.setVolume).mockRejectedValue("playerUnavailable");
      await connectPlayer();
      expect(stored()).toEqual({ volume: 0.3, repeat: "off", shuffle: false });
    });
  });
});
