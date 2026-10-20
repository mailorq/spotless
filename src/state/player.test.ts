// SPDX-License-Identifier: GPL-3.0-or-later
import { listenToPlayer, player, type PlayerListeners, type PlayerState } from "../ipc/player";
import { connectPlayer, usePlayerStore, usePositionStore } from "./player";

vi.mock("../ipc/player", () => ({
  listenToPlayer: vi.fn(),
  player: { snapshot: vi.fn() },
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
});
