// SPDX-License-Identifier: GPL-3.0-or-later
import { library, type TrackFacts, type TrackSummary } from "../ipc/library";
import { track } from "../test-fixtures";
import { followCurrentTrack, readCurrentTrack } from "./currentTrack";
import { useLibraryStore } from "./library";
import { usePlayerStore } from "./player";

vi.mock("../ipc/library", () => ({ MAX_PAGE: 500, library: { trackFacts: vi.fn() } }));

const known = (id: string) => useLibraryStore.getState().byId.get(id);
const facts = (summary: TrackSummary): TrackFacts => ({
  track: summary,
  albumArtist: null,
  year: null,
  channels: 2,
  sizeBytes: 1,
  addedAtMs: 1,
});

function play(trackId: string | null) {
  usePlayerStore.setState({
    state: {
      status: "playing",
      current: trackId === null ? null : { entryId: 1, trackId },
      repeat: "off",
      shuffle: false,
      error: null,
    } as never,
  });
}

describe("the track that plays", () => {
  let unfollow: () => void;

  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(library.trackFacts).mockImplementation(async (id) => facts(track(id, { cover: `cover-${id}` })));
    useLibraryStore.setState({ byId: new Map([["listed", track("listed")]]) });
    play(null);
    unfollow = followCurrentTrack();
  });

  afterEach(() => unfollow());

  it("is read when no list has it, once", async () => {
    play("listed");
    play("far");
    play("far");
    await vi.waitFor(() => expect(known("far")?.cover).toBe("cover-far"));
    expect(library.trackFacts).toHaveBeenCalledExactlyOnceWith("far");
  });

  it("is read again after a change of the library", async () => {
    await readCurrentTrack();
    expect(library.trackFacts).not.toHaveBeenCalled();
    play("listed");
    await readCurrentTrack();
    expect(known("listed")?.cover).toBe("cover-listed");
  });

  it("keeps what is known of it when it cannot be read", async () => {
    vi.mocked(library.trackFacts).mockRejectedValue("listChanged");
    play("listed");
    await readCurrentTrack();
    expect(known("listed")).toEqual(track("listed"));
  });

  it("is not followed any more once the window lets go", () => {
    unfollow();
    play("far");
    expect(library.trackFacts).not.toHaveBeenCalled();
  });
});
