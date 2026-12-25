// SPDX-License-Identifier: GPL-3.0-or-later
import { library } from "../ipc/library";
import type { Entry } from "../ipc/player";
import { track } from "../test-fixtures";
import { useLibraryStore } from "./library";
import { usePlayerStore } from "./player";
import { followPlayerTracks, refreshPlayerTracks, VISIBLE_UPCOMING } from "./playerTracks";

vi.mock("../ipc/library", () => ({ MAX_PAGE: 500, library: { tracksById: vi.fn() } }));

const known = (id: string) => useLibraryStore.getState().byId.get(id);
const entry = (trackId: string): Entry => ({ entryId: 1, trackId });
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

function play(trackId: string | null) {
  usePlayerStore.setState({
    state: {
      status: "playing",
      current: trackId === null ? null : entry(trackId),
      repeat: "off",
      shuffle: false,
      error: null,
    } as never,
  });
}

function queue(...trackIds: string[]) {
  const upcoming = trackIds.map(entry);
  usePlayerStore.setState({ queue: { current: null, upcoming, upcomingTotal: upcoming.length } });
}

describe("the tracks of the player bar and the queue", () => {
  let unfollow: () => void;

  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(library.tracksById).mockImplementation(async (ids) =>
      ids.map((id) => track(id, { cover: `cover-${id}` })),
    );
    useLibraryStore.setState({ byId: new Map([["listed", track("listed")]]) });
    usePlayerStore.setState({ state: null, queue: null });
    unfollow = followPlayerTracks();
  });

  afterEach(() => unfollow());

  it("are read when no list has them, once", async () => {
    play("listed");
    play("far");
    play("far");
    queue("listed", "far", "next", "next");
    await flush();
    expect(known("far")?.cover).toBe("cover-far");
    expect(known("listed")?.cover).toBeNull();
    expect(vi.mocked(library.tracksById).mock.calls).toEqual([[["far"]], [["next"]]]);
  });

  it("are read only as far as the queue shows them", () => {
    queue(...Array.from({ length: 1_000 }, (_, index) => `t${index}`));
    expect(library.tracksById).toHaveBeenCalledOnce();
    expect(vi.mocked(library.tracksById).mock.calls[0]![0]).toHaveLength(VISIBLE_UPCOMING);
  });

  it("are not asked for again when the library does not have them any more", async () => {
    vi.mocked(library.tracksById).mockResolvedValue([]);
    queue("gone");
    await flush();
    queue("gone", "listed");
    expect(library.tracksById).toHaveBeenCalledOnce();
  });

  it("are read again after a change of the library, also when they come into sight later", async () => {
    await refreshPlayerTracks();
    expect(library.tracksById).not.toHaveBeenCalled();
    queue("listed");
    await flush();
    expect(known("listed")?.cover).toBe("cover-listed");
  });

  it("ignore an answer from before a change of the library that comes after a newer one", async () => {
    let answerLate: (tracks: ReturnType<typeof track>[]) => void = () => {};
    vi.mocked(library.tracksById).mockReturnValueOnce(new Promise((resolve) => (answerLate = resolve)));
    play("far");
    await refreshPlayerTracks();
    expect(known("far")?.cover).toBe("cover-far");
    answerLate([track("far", { cover: "cover-old" })]);
    await flush();
    expect(known("far")?.cover).toBe("cover-far");
  });

  it("keep what is known of them when they cannot be read, until the queue changes", async () => {
    vi.mocked(library.tracksById).mockRejectedValueOnce("storageFailed");
    play("listed");
    await refreshPlayerTracks();
    expect(known("listed")).toEqual(track("listed"));
    queue("listed");
    await flush();
    expect(known("listed")?.cover).toBe("cover-listed");
  });

  it("are not followed any more once the window lets go", () => {
    unfollow();
    play("far");
    expect(library.tracksById).not.toHaveBeenCalled();
  });
});
