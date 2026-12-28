// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useKeptFocus } from "../../app/keptFocus";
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

  it("shows the large cover of what plays and the small ones of what follows", () => {
    mockConvertFileSrc("windows");
    const byId = [track("t1", { cover: "c1" }), track("t2", { cover: "c2" }), track("t3")];
    useLibraryStore.setState({ byId: new Map(byId.map((item) => [item.id, item])) });
    const [current, ...upcoming] = entries(3);
    usePlayerStore.setState({ state: null, queue: { current: current!, upcoming, upcomingTotal: upcoming.length } });
    render(<QueuePanel />);
    const pictures = (name: string) =>
      [...screen.getByRole("region", { name }).querySelectorAll("img")].map((picture) => picture.getAttribute("src"));
    expect(pictures("Now playing")).toEqual(["http://cover.localhost/c1"]);
    expect(pictures("Next up")).toEqual(["http://cover.localhost/c2-small"]);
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

describe("the keyboard in the queue", () => {
  function Queue() {
    useKeptFocus();
    return <QueuePanel />;
  }
  const buttons = () => screen.getAllByRole("button", { name: /from the queue/ });
  const focused = () => buttons().indexOf(document.activeElement as HTMLElement);
  const press = (key: string) => fireEvent.keyDown(document.activeElement!, { key });
  /** Plays the first of the entries and leaves the others in the queue. */
  const queue = ([current, ...upcoming]: Entry[]) =>
    act(async () =>
      usePlayerStore.setState({
        state: null,
        queue: { current: current ?? null, upcoming, upcomingTotal: upcoming.length },
      }),
    );

  beforeEach(() => {
    useLocaleStore.setState({ locale: "en" });
    useLibraryStore.setState({ byId: new Map(tracks(9).map((item) => [item.id, item])) });
  });

  it("has one tab stop and moves between the rows with the arrow keys, Home and End", async () => {
    await queue(entries(4));
    render(<Queue />);
    expect(buttons().map((button) => button.tabIndex)).toEqual([0, -1, -1, -1]);
    expect(screen.getByRole("complementary", { name: "Queue" })).toHaveAccessibleDescription(/arrow keys/);
    act(() => buttons()[0]!.focus());
    press("ArrowDown");
    expect(focused()).toBe(1);
    expect(buttons().map((button) => button.tabIndex)).toEqual([-1, 0, -1, -1]);
    press("End");
    press("ArrowDown");
    expect(focused()).toBe(3);
    press("ArrowUp");
    expect(focused()).toBe(2);
    press("Home");
    press("ArrowUp");
    expect(focused()).toBe(0);
  });

  it("goes to the row that takes the place of a removed one, then to the panel", async () => {
    const all = entries(4);
    await queue(all);
    render(<Queue />);
    act(() => buttons()[2]!.focus());
    await queue([all[0]!, all[1]!, all[3]!]);
    expect(focused()).toBe(2);
    expect(document.activeElement).toHaveAccessibleName("Remove Track t4 from the queue");
    await queue([all[0]!, all[1]!]);
    expect(document.activeElement).toHaveAccessibleName("Remove Track t2 from the queue");
    await queue([]);
    expect(screen.getByRole("complementary", { name: "Queue" })).toHaveFocus();
  });

  it("stays with its track while the queue plays on, also when that track starts", async () => {
    const all = entries(5);
    await queue(all);
    render(<Queue />);
    act(() => buttons()[2]!.focus());
    await queue(all.slice(1));
    expect(document.activeElement).toHaveAccessibleName("Remove Track t3 from the queue");
    await queue(all.slice(2));
    expect(document.activeElement).toHaveAccessibleName("Remove Track t3 from the queue");
    await queue(all.slice(3));
    expect(document.activeElement).toHaveAccessibleName("Remove Track t4 from the queue");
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
