// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { library, listenToLibrary, type TrackSummary } from "../../ipc/library";
import { player, type Entry } from "../../ipc/player";
import { playlists } from "../../ipc/playlists";
import { connectLibrary } from "../../state/browse";
import { useLibraryStore } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { VISIBLE_UPCOMING } from "../../state/playerTracks";
import { deferred, pagesOf, settle, track, tracks } from "../../test-fixtures";
import { QueuePanel } from "./QueuePanel";

vi.mock("../../ipc/player", () => ({ player: { remove: vi.fn() } }));
vi.mock("../../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), tracksById: vi.fn(), albums: vi.fn(), artists: vi.fn(), groups: vi.fn() },
  listenToLibrary: vi.fn(),
}));
vi.mock("../../ipc/playlists", () => ({ playlists: { list: vi.fn() } }));

function entries(count: number, from = 1): Entry[] {
  return Array.from({ length: count }, (_, index) => ({ entryId: from + index, trackId: `t${from + index}` }));
}

describe("QueuePanel", () => {
  beforeEach(() => {
    vi.mocked(player.remove).mockResolvedValue(undefined);
    useLocaleStore.setState({ locale: "en" });
    useLibraryStore.setState({
      byId: new Map([
        [
          "t1",
          {
            id: "t1",
            title: "First",
            artists: [],
            album: null,
            albumId: null,
            trackNumber: null,
            discNumber: null,
            durationMs: null,
            container: "mp3",
            codec: "mp3",
            bitrateKbps: 192,
            sampleRateHz: 44100,
            lossless: false,
            cover: null,
          },
        ],
      ]),
    });
  });

  it("says when the queue is empty", () => {
    usePlayerStore.setState({ state: null, queue: { current: null, upcoming: [], upcomingTotal: 0 } });
    render(<QueuePanel />);
    expect(screen.getByText("The queue is empty")).toBeInTheDocument();
  });

  it("shows the current and upcoming entries and removes one", () => {
    const [current, ...upcoming] = entries(3);
    usePlayerStore.setState({ state: null, queue: { current: current!, upcoming, upcomingTotal: upcoming.length } });
    render(<QueuePanel />);
    const now = screen.getByRole("region", { name: "Now playing" });
    expect(within(now).getByText("First")).toBeInTheDocument();
    expect(within(now).getByText("Unknown artist")).toBeInTheDocument();
    const next = screen.getByRole("region", { name: "Next up" });
    expect(within(next).getAllByRole("listitem")).toHaveLength(2);
    fireEvent.click(screen.getByRole("button", { name: "Remove First from the queue" }));
    expect(player.remove).toHaveBeenCalledWith(1);
  });

  it("can be dismissed where it covers the list", () => {
    usePlayerStore.setState({ state: null, queue: { current: null, upcoming: [], upcomingTotal: 0 } });
    const onDismiss = vi.fn();
    render(<QueuePanel onDismiss={onDismiss} />);
    const queue = screen.getByRole("complementary", { name: "Queue" });
    fireEvent.keyDown(queue, { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Hide the queue" }));
    expect(onDismiss).toHaveBeenCalledTimes(2);
  });

  it("summarizes entries beyond the rendered rows", () => {
    const upcoming = entries(VISIBLE_UPCOMING + 50, 2);
    usePlayerStore.setState({
      state: null,
      queue: { current: entries(1)[0]!, upcoming, upcomingTotal: 900 },
    });
    render(<QueuePanel />);
    expect(screen.getAllByRole("listitem")).toHaveLength(VISIBLE_UPCOMING);
    expect(screen.getByText("and 700 more tracks")).toBeInTheDocument();
  });

  it("says that a track has no title rather than leaving its row blank", () => {
    useLibraryStore.setState({ byId: new Map([["t1", track("t1", { title: "" })]]) });
    usePlayerStore.setState({ state: null, queue: { current: entries(1)[0]!, upcoming: [], upcomingTotal: 0 } });
    render(<QueuePanel />);
    expect(screen.getByText("Unknown track")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Remove Unknown track from the queue" })).toBeInTheDocument();
  });
});

describe("the queue past the loaded pages of a list", () => {
  let changed: () => void;
  let disconnect: () => void;
  const named = (ids: string[], title = "Track") => ids.map((id) => track(id, { title: `${title} ${id}` }));

  /** Plays `t<from>` with `count` tracks after it. */
  function play(from: number, count: number) {
    const [current, ...upcoming] = entries(count + 1, from);
    act(() =>
      usePlayerStore.setState({ queue: { current: current!, upcoming, upcomingTotal: upcoming.length } }),
    );
  }

  beforeEach(async () => {
    vi.clearAllMocks();
    useLocaleStore.setState({ locale: "en" });
    useLibraryStore.setState({ byId: new Map() });
    usePlayerStore.setState({ state: null, queue: null });
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(700)));
    vi.mocked(library.tracksById).mockImplementation(async (ids) => named(ids));
    vi.mocked(library.albums).mockResolvedValue([]);
    vi.mocked(library.artists).mockResolvedValue([]);
    vi.mocked(library.groups).mockResolvedValue({ noAlbum: 0, noArtist: 0 });
    vi.mocked(playlists.list).mockResolvedValue([]);
    vi.mocked(listenToLibrary).mockImplementation(async (callback) => {
      changed = callback;
      return () => {};
    });
    disconnect = await connectLibrary();
    render(<QueuePanel />);
    await settle();
  });

  afterEach(() => disconnect());

  it("names every row, with one request for the tracks no list has", async () => {
    play(450, 249);
    await settle();
    expect(screen.queryByText("Unknown track")).toBeNull();
    expect(screen.queryByText("Unknown artist")).toBeNull();
    expect(screen.getByText("Track t450")).toBeInTheDocument();
    expect(screen.getByText("Track t650")).toBeInTheDocument();
    const missing = tracks(151, 500).map(({ id }) => id);
    expect(library.tracksById).toHaveBeenCalledExactlyOnceWith(missing);
  });

  it("reads the names again after a change of the library and drops an answer from before it", async () => {
    const late = deferred<TrackSummary[]>();
    vi.mocked(library.tracksById).mockReturnValueOnce(late.promise);
    play(600, 2);
    vi.mocked(library.tracksById).mockImplementation(async (ids) => named(ids, "Renamed"));
    act(() => changed());
    await settle();
    expect(screen.getByText("Renamed t602")).toBeInTheDocument();
    await act(async () => late.resolve(named(["t600", "t601", "t602"])));
    expect(screen.getByText("Renamed t602")).toBeInTheDocument();
    expect(screen.queryByText("Track t602")).toBeNull();
  });

  it("stays usable when the names cannot be read and asks again with the next change of the queue", async () => {
    vi.mocked(player.remove).mockResolvedValue(undefined);
    vi.mocked(library.tracksById).mockRejectedValueOnce("storageFailed");
    play(600, 2);
    await settle();
    expect(screen.getAllByText("Unknown track")).toHaveLength(3);
    fireEvent.click(screen.getAllByRole("button", { name: "Remove Unknown track from the queue" })[2]!);
    expect(player.remove).toHaveBeenCalledWith(602);

    play(600, 1);
    await settle();
    expect(screen.queryByText("Unknown track")).toBeNull();
    expect(screen.getByText("Track t601")).toBeInTheDocument();
  });
});
