// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { App } from "./App";
import { useLocaleStore } from "./i18n";
import { listenToImport } from "./ipc/import";
import { library, listenToLibrary } from "./ipc/library";
import { type FolderOffer, type LibraryLocation, locations } from "./ipc/location";
import { listenToPlayer, player } from "./ipc/player";
import { type PlaylistCard, playlists } from "./ipc/playlists";
import { installer, listenToTools } from "./ipc/tools";
import { updatesSupported } from "./ipc/platform";
import { listenToUpdates, updater } from "./ipc/updates";
import { useBrowseStore } from "./state/browse";
import { useImportStore } from "./state/import";
import { useAlbums, useArtists, usePlaylists } from "./state/library";
import { useLocationStore } from "./state/location";
import { usePanels } from "./state/panels";
import { usePlayerStore } from "./state/player";
import { usePlaylistDialogs } from "./state/playlistDialogs";
import { clearSearch } from "./state/search";
import { useToolsStore } from "./state/tools";
import { useUpdateStore } from "./state/updates";
import { album, deferred, pagesOf, playlist, settle, tracks } from "./test-fixtures";

vi.mock("./ipc/player", () => ({
  MAX_QUEUE: 100_000,
  listenToPlayer: vi.fn(),
  player: { snapshot: vi.fn(), toggle: vi.fn(), next: vi.fn(), previous: vi.fn(), playTracks: vi.fn() },
}));
vi.mock("./ipc/library", () => ({
  MAX_PAGE: 500,
  MAX_QUERY: 200,
  library: {
    tracks: vi.fn(),
    albums: vi.fn(),
    artists: vi.fn(),
    albumTracks: vi.fn(),
    artistTracks: vi.fn(),
    search: vi.fn(),
    searchTracks: vi.fn(),
  },
  listenToLibrary: vi.fn(),
}));
vi.mock("./ipc/playlists", () => ({
  MAX_PLAYLIST_NAME: 200,
  MAX_PLAYLIST_TRACKS: 100_000,
  playlists: { list: vi.fn(), tracks: vi.fn(), create: vi.fn(), rename: vi.fn(), delete: vi.fn() },
}));
vi.mock("./ipc/import", () => ({
  importer: { chooseFolder: vi.fn(), scan: vi.fn(), start: vi.fn(), cancel: vi.fn() },
  listenToImport: vi.fn(),
}));

vi.mock("./ipc/tools", () => ({
  installer: { status: vi.fn(), download: vi.fn(), pickArchive: vi.fn(), cancel: vi.fn() },
  listenToTools: vi.fn(),
}));
vi.mock("./ipc/location", () => ({
  locations: { current: vi.fn(), suggest: vi.fn(), chooseFolder: vi.fn(), use: vi.fn(), retry: vi.fn() },
}));
vi.mock("./ipc/updates", () => ({
  updater: { check: vi.fn(), install: vi.fn(), cancel: vi.fn(), openPage: vi.fn() },
  listenToUpdates: vi.fn(),
}));
vi.mock("./ipc/platform", () => ({ updatesSupported: vi.fn() }));

const open: LibraryLocation = { state: "open", path: "D:\\Music\\Spotless", availableBytes: 500 * 1024 ** 3 };
const suggested: FolderOffer = {
  id: 1,
  path: "C:\\Users\\me\\AppData\\Local\\Spotless\\library",
  existing: false,
  availableBytes: 120 * 1024 ** 3,
  lowSpace: false,
};

/** The location store as it is before the first answer, or with `location` known already. */
function resetLocation(location: LibraryLocation | null) {
  useLocationStore.setState({
    location,
    loadError: null,
    offer: null,
    busy: null,
    error: null,
    failures: 0,
    restarting: false,
    openedHere: false,
  });
}

const missing = {
  state: "missing" as const,
  offer: {
    source: "github.com/FFmpeg-Builds/FFmpeg-Builds",
    url: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/a/ffmpeg.zip",
    downloadBytes: 82_792_900,
    installedBytes: 162_183_651,
    license: "LGPL-3.0-or-later",
  },
};

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

/** The start of the application as far as updates go: nothing asked, nothing newer. */
function resetUpdates() {
  useUpdateStore.setState({ started: false, release: null, putOff: false, visible: false });
  vi.mocked(updatesSupported).mockReturnValue(true);
  vi.mocked(listenToUpdates).mockResolvedValue(() => {});
  vi.mocked(updater.check).mockResolvedValue(null);
}

function setWidth(layout: "wide" | "medium" | "narrow") {
  const matches = (query: string) =>
    query.includes("68.75em") ? layout === "wide" : query.includes("45em") ? layout !== "narrow" : false;
  window.matchMedia = vi.fn((query: string) => ({
    matches: matches(query),
    media: query,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  })) as unknown as typeof window.matchMedia;
}

/** Plays the first of the tracks and leaves the others in the queue. */
function queueUp(...ids: string[]) {
  const [current = null, ...upcoming] = ids.map((trackId, index) => ({ entryId: index + 1, trackId }));
  usePlayerStore.setState({ queue: { current, upcoming, upcomingTotal: upcoming.length } });
}

describe("App", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    usePlayerStore.setState({ state: null, queue: null });
    usePanels.setState({ library: null, covers: false, queue: null });
    Reflect.deleteProperty(window, "matchMedia");
    useLocaleStore.setState({ locale: "en" });
    useBrowseStore.setState({ view: { kind: "all" } });
    usePlaylists.setState({ items: [], complete: false, source: null });
    usePlaylistDialogs.setState({ dialog: null, focusAfter: null });
    useAlbums.setState({ items: [], complete: false, source: null });
    useArtists.setState({ items: [], complete: false, source: null });
    vi.mocked(listenToPlayer).mockResolvedValue(() => {});
    vi.mocked(listenToLibrary).mockResolvedValue(() => {});
    vi.mocked(listenToImport).mockResolvedValue(() => {});
    vi.mocked(listenToTools).mockResolvedValue(() => {});
    vi.mocked(installer.status).mockResolvedValue({ state: "ready", offer: missing.offer });
    const none = { items: [], total: 0 };
    vi.mocked(library.search).mockResolvedValue({ trackCount: 2, albums: none, artists: none, playlists: none });
    vi.mocked(library.searchTracks).mockImplementation((_, limit, offset) => pagesOf(tracks(2))(limit, offset));
    clearSearch();
    localStorage.clear();
    useImportStore.setState({ visible: false, phase: { step: "intro" }, error: null });
    useToolsStore.setState({ state: "unknown", offer: null, visible: false, phase: { step: "offer" }, error: null });
    vi.mocked(player.snapshot).mockResolvedValue({ state: null, queue: null, position: null });
    vi.mocked(player.toggle).mockResolvedValue(undefined);
    vi.mocked(playlists.list).mockImplementation(pagesOf([]));
    vi.mocked(playlists.tracks).mockResolvedValue([]);
    vi.mocked(library.tracks).mockImplementation(pagesOf([]));
    vi.mocked(library.albums).mockImplementation(pagesOf([]));
    vi.mocked(library.artists).mockImplementation(pagesOf([]));
    vi.mocked(locations.current).mockResolvedValue(open);
    resetLocation(open);
    resetUpdates();
  });

  it("renders the application title as a level 1 heading", async () => {
    render(<App />);
    expect(screen.getByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
    await settle();
  });

  it("connects to the player, the library, the import and ffmpeg on start", async () => {
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Your library is empty" })).toBeInTheDocument();
    expect(listenToPlayer).toHaveBeenCalledOnce();
    expect(listenToLibrary).toHaveBeenCalledOnce();
    expect(listenToImport).toHaveBeenCalledOnce();
    expect(listenToTools).toHaveBeenCalledOnce();
    expect(installer.status).toHaveBeenCalledOnce();
    expect(library.tracks).toHaveBeenCalledWith(500, 0);
    expect(library.albums).toHaveBeenCalledWith(500, 0);
    expect(library.artists).toHaveBeenCalledWith(500, 0);
  });

  it("stops listening when it unmounts", async () => {
    const stops = [vi.fn(), vi.fn(), vi.fn(), vi.fn()];
    vi.mocked(listenToPlayer).mockResolvedValue(stops[0]!);
    vi.mocked(listenToLibrary).mockResolvedValue(stops[1]!);
    vi.mocked(listenToImport).mockResolvedValue(stops[2]!);
    vi.mocked(listenToTools).mockResolvedValue(stops[3]!);
    const { unmount } = render(<App />);
    await flush();
    unmount();
    stops.forEach((stop) => expect(stop).toHaveBeenCalledOnce());
  });

  it("puts the regions in the order library, list, queue, player", async () => {
    queueUp("a");
    render(<App />);
    await flush();
    const order = [
      screen.getByRole("navigation", { name: "Library" }),
      screen.getByRole("main", { name: "Your library is empty" }),
      screen.getByRole("complementary", { name: "Queue" }),
      screen.getByRole("region", { name: "Player" }),
    ];
    for (let index = 1; index < order.length; index += 1) {
      expect(order[index - 1]!.compareDocumentPosition(order[index]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    }
  });

  it("opens an album from the library panel", async () => {
    vi.mocked(library.albums).mockImplementation(pagesOf([album("al1", { title: "Blue" })]));
    const pages = pagesOf(tracks(2));
    vi.mocked(library.albumTracks).mockImplementation((_, limit, offset) => pages(limit, offset));
    render(<App />);
    await flush();
    fireEvent.click(screen.getByRole("option", { name: "Blue, Album • Artist" }));
    await flush();
    expect(screen.getByRole("heading", { level: 2, name: "Blue" })).toBeInTheDocument();
    expect(screen.getByRole("grid", { name: "Blue" })).toBeInTheDocument();
  });

  it("starts with the wall of albums, or with the tracks where there are no albums", async () => {
    useBrowseStore.setState({ view: { kind: "albums" } });
    vi.mocked(library.albums).mockImplementation(pagesOf([album("al1", { title: "Blue" }), album("al2")]));
    const { unmount } = render(<App />);
    await flush();
    const wall = screen.getByRole("list", { name: "Albums" });
    fireEvent.click(screen.getByRole("link", { name: "Skip to the open list" }));
    expect(within(wall).getByRole("button", { name: "Blue, Artist, 2001" })).toHaveFocus();
    unmount();

    vi.mocked(library.albums).mockImplementation(pagesOf([]));
    render(<App />);
    await flush();
    expect(screen.queryByRole("list", { name: "Albums" })).not.toBeInTheDocument();
    expect(useBrowseStore.getState().view).toEqual({ kind: "all" });
    expect(screen.queryByRole("option", { name: /^Albums/ })).not.toBeInTheDocument();
  });

  it("makes a playlist from the library panel of a narrow window and shows it", async () => {
    setWidth("narrow");
    vi.mocked(playlists.create).mockResolvedValue(playlist("pl1", { name: "Road", trackCount: 0 }));
    render(<App />);
    await flush();
    fireEvent.click(screen.getByRole("button", { name: "Show the library" }));
    fireEvent.click(screen.getByRole("button", { name: "New playlist" }));
    const name = screen.getByRole<HTMLInputElement>("textbox", { name: "Name" });
    fireEvent.change(name, { target: { value: "Road" } });
    fireEvent.submit(name.form!);
    await flush();
    expect(screen.getByRole("heading", { level: 2, name: "Road" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show the library" })).toHaveAttribute("aria-expanded", "false");
    expect(document.activeElement).toBe(document.getElementById("main"));
  });

  it("deletes a playlist with the keyboard and moves the focus to the card in its place", async () => {
    const cards: PlaylistCard[] = [playlist("pl1", { name: "One" }), playlist("pl2", { name: "Two" })];
    vi.mocked(playlists.list).mockImplementation(pagesOf(cards));
    vi.mocked(playlists.delete).mockResolvedValue(null);
    render(<App />);
    await flush();
    act(() => screen.getByRole("option", { name: "One, Playlist" }).focus());
    fireEvent.keyDown(document.activeElement!, { key: "Delete" });
    fireEvent.click(screen.getByRole("button", { name: "Delete playlist" }));
    await flush();
    expect(playlists.delete).toHaveBeenCalledWith("pl1");
    expect(screen.queryByRole("option", { name: "One, Playlist" })).not.toBeInTheDocument();
    expect(document.activeElement).toHaveAccessibleName("Two, Playlist");
  });

  it("renames the open playlist from its header", async () => {
    vi.mocked(playlists.list).mockImplementation(pagesOf([playlist("pl1", { name: "One" })]));
    vi.mocked(playlists.rename).mockResolvedValue(playlist("pl1", { name: "Night" }));
    render(<App />);
    await flush();
    fireEvent.click(screen.getByRole("option", { name: "One, Playlist" }));
    await flush();
    const more = screen.getByRole("button", { name: "More actions for One" });
    fireEvent.click(more);
    fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
    const name = screen.getByRole<HTMLInputElement>("textbox", { name: "Name" });
    fireEvent.change(name, { target: { value: "Night" } });
    fireEvent.submit(name.form!);
    await flush();
    expect(screen.getByRole("heading", { level: 2, name: "Night" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Night, Playlist" })).toHaveAttribute("aria-selected", "true");
  });

  it("opens the import from the header and from the empty library", async () => {
    render(<App />);
    await flush();
    const [header, empty] = screen.getAllByRole("button", { name: "Import a folder" });
    fireEvent.click(header!);
    expect(screen.getByRole("dialog", { name: "Import a folder" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    fireEvent.click(empty!);
    expect(screen.getByRole("dialog", { name: "Import a folder" })).toBeInTheDocument();
  });

  it("offers ffmpeg at the first start and not again once dismissed", async () => {
    vi.mocked(installer.status).mockResolvedValue(missing);
    const first = render(<App />);
    await flush();
    const offer = screen.getByRole("dialog", { name: "Import needs FFmpeg" });
    expect(document.activeElement).toBe(within(offer).getByRole("button", { name: "Download" }));
    fireEvent(offer, new Event("cancel", { cancelable: true }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(localStorage.getItem("spotless.toolsOffer")).toBe("dismissed");
    first.unmount();

    useToolsStore.setState({ state: "unknown", offer: null, visible: false, phase: { step: "offer" }, error: null });
    render(<App />);
    await flush();
    expect(installer.status).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(installer.download).not.toHaveBeenCalled();
  });

  it("leads both import buttons to the offer while ffmpeg is missing", async () => {
    localStorage.setItem("spotless.toolsOffer", "dismissed");
    vi.mocked(installer.status).mockResolvedValue(missing);
    render(<App />);
    await flush();
    for (const button of screen.getAllByRole("button", { name: "Import a folder" })) {
      fireEvent.click(button);
      const offer = screen.getByRole("dialog", { name: "Import needs FFmpeg" });
      expect(screen.queryByRole("dialog", { name: "Import a folder" })).not.toBeInTheDocument();
      fireEvent.click(within(offer).getByRole("button", { name: "Close" }));
    }
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("opens the import as before where ffmpeg cannot be offered", async () => {
    vi.mocked(installer.status).mockResolvedValue({ state: "unsupported", offer: null });
    render(<App />);
    await flush();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.click(screen.getAllByRole("button", { name: "Import a folder" })[0]!);
    expect(screen.getByRole("dialog", { name: "Import a folder" })).toBeInTheDocument();
  });

  it("opens the queue beside the list when something plays and folds it away when it runs out", async () => {
    render(<App />);
    await flush();
    const shown = () => screen.queryByRole("complementary", { name: "Queue" });
    expect(shown()).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show the queue" })).toHaveAttribute("aria-expanded", "false");
    act(() => queueUp("a", "b"));
    expect(shown()).toBeInTheDocument();
    act(() => within(shown()!).getAllByRole("button")[0]!.focus());
    act(() => queueUp());
    expect(shown()).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show the queue" })).toHaveFocus();
  });

  it("keeps the queue as the user left it, whatever plays", async () => {
    queueUp("a");
    render(<App />);
    await flush();
    const shown = () => screen.queryByRole("complementary", { name: "Queue" });
    fireEvent.click(screen.getByRole("button", { name: "Hide the queue" }));
    act(() => queueUp());
    act(() => queueUp("b"));
    expect(shown()).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show the queue" }));
    act(() => queueUp());
    expect(shown()).toHaveTextContent("The queue is empty");
  });

  it("hides and shows the queue", async () => {
    queueUp("a");
    render(<App />);
    expect(screen.getByRole("complementary", { name: "Queue" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Hide the queue" }));
    expect(screen.queryByRole("complementary", { name: "Queue" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show the queue" }));
    expect(screen.getByRole("complementary", { name: "Queue" })).toBeInTheDocument();
    await settle();
  });

  it("lays the queue over the list in a medium window and closes it with Escape", async () => {
    setWidth("medium");
    render(<App />);
    expect(screen.queryByRole("complementary", { name: "Queue" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show the queue" }));
    const queue = screen.getByRole("complementary", { name: "Queue" });
    expect(queue).toHaveClass("queue--overlay");
    expect(document.activeElement).toBe(queue);
    fireEvent.keyDown(queue, { key: "Escape" });
    expect(screen.queryByRole("complementary", { name: "Queue" })).not.toBeInTheDocument();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Show the queue" }));
    await settle();
  });

  it("searches from the header and moves there with Ctrl+F", async () => {
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
    render(<App />);
    const field = within(screen.getByRole("banner")).getByRole<HTMLInputElement>("searchbox");
    await screen.findByRole("heading", { name: "All tracks" });
    fireEvent.change(field, { target: { value: "blue" } });
    expect(await screen.findByRole("heading", { name: "Results for “blue”" })).toBeInTheDocument();
    fireEvent.keyDown(document.body, { key: "f", ctrlKey: true });
    expect(field).toHaveFocus();
    expect([field.selectionStart, field.selectionEnd]).toEqual([0, 4]);

    act(() => screen.getByRole("button", { name: "Settings" }).focus());
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    fireEvent.keyDown(document.activeElement!, { key: "f", ctrlKey: true });
    expect(field).not.toHaveFocus();
    await settle();
  });

  it("has a divider in each gap of a wide window, in the order of the areas", async () => {
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
    queueUp("t0", "t1");
    render(<App />);
    await flush();
    const areas = [...document.querySelectorAll("#library-panel, .divider, #main, #queue-panel")];
    expect(areas.map((area) => area.id || area.getAttribute("aria-label"))).toEqual([
      "library-panel",
      "Width of the library",
      "main",
      "Width of the queue",
      "queue-panel",
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Hide the queue" }));
    expect(screen.getAllByRole("separator")).toHaveLength(1);
    await settle();
  });

  it.each(["medium", "narrow"] as const)("has no dividers in a %s window, whatever was chosen in a wide one", async (layout) => {
    usePanels.setState({ library: 20, covers: true, queue: 28 });
    setWidth(layout);
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
    render(<App />);
    await flush();
    fireEvent.click(screen.getByRole("button", { name: "Show the queue" }));
    expect(screen.queryByRole("separator")).toBeNull();
    // The window decides about the covers there.
    expect(document.querySelectorAll(".panel--collapsed")).toHaveLength(layout === "medium" ? 1 : 0);
    expect(document.querySelector<HTMLElement>(".shell")!.style.getPropertyValue("--panel-width")).toBe("");
    await settle();
  });

  it("shows only the covers of the library when the user wants it", async () => {
    render(<App />);
    await flush();
    const divider = screen.getByRole("separator", { name: "Width of the library" });
    fireEvent.keyDown(divider, { key: "Enter" });
    expect(document.querySelector(".panel--collapsed")).toBeInTheDocument();
    expect(screen.getByRole("option", { name: /All tracks/ })).toBeInTheDocument();
    fireEvent.keyDown(divider, { key: "Enter" });
    expect(document.querySelector(".panel--collapsed")).toBeNull();
    await settle();
  });

  it.each(["medium", "narrow"] as const)("takes the queue off the list in a %s window when the field is used", async (layout) => {
    setWidth(layout);
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(3)));
    render(<App />);
    await flush();
    fireEvent.click(screen.getByRole("button", { name: "Show the queue" }));
    expect(screen.getByRole("complementary", { name: "Queue" })).toBeInTheDocument();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "blue" } });
    expect(screen.queryByRole("complementary", { name: "Queue" })).not.toBeInTheDocument();
    expect(await screen.findByRole("heading", { name: "Results for “blue”" })).toBeInTheDocument();
    await settle();
  });

  it("slides the library in and out in a narrow window", async () => {
    setWidth("narrow");
    render(<App />);
    await flush();
    const panel = screen.getByRole("navigation", { hidden: true });
    expect(panel).toHaveAttribute("inert");
    const toggle = screen.getByRole("button", { name: "Show the library" });
    fireEvent.click(toggle);
    expect(panel).not.toHaveAttribute("inert");
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(document.activeElement).toHaveAttribute("role", "option");
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(panel).toHaveAttribute("inert");
    expect(document.activeElement).toBe(toggle);
    expect(screen.getByRole("button", { name: "Volume" })).toHaveAttribute("aria-expanded", "false");
  });

  it("gives the focus back to its button when the library of a narrow window is clicked away", async () => {
    setWidth("narrow");
    const { container } = render(<App />);
    await flush();
    fireEvent.click(screen.getByRole("button", { name: "Show the library" }));
    fireEvent.click(container.querySelector(".scrim")!);
    expect(screen.getByRole("button", { name: "Show the library" })).toHaveFocus();
  });

  it("moves the focus from the library of a narrow window to the view it opened", async () => {
    setWidth("narrow");
    vi.mocked(playlists.list).mockImplementation(pagesOf([playlist("pl1", { name: "One" })]));
    render(<App />);
    await flush();
    fireEvent.click(screen.getByRole("button", { name: "Show the library" }));
    const card = screen.getByRole("option", { name: "One, Playlist" });
    act(() => card.focus());
    fireEvent.keyDown(card, { key: "Enter" });
    await flush();
    expect(screen.getByRole("main", { name: /^One/ })).toHaveFocus();
  });

  it("toggles playback with the space key outside of controls", async () => {
    render(<App />);
    fireEvent.keyDown(document.body, { key: " " });
    expect(player.toggle).toHaveBeenCalledOnce();
    fireEvent.keyDown(screen.getByRole("button", { name: "Settings" }), { key: " " });
    expect(player.toggle).toHaveBeenCalledOnce();
    await settle();
  });
});

describe("App before a library is open", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    Reflect.deleteProperty(window, "matchMedia");
    localStorage.clear();
    useLocaleStore.setState({ locale: "en" });
    useBrowseStore.setState({ view: { kind: "all" } });
    useImportStore.setState({ visible: false, phase: { step: "intro" }, error: null });
    useToolsStore.setState({ state: "unknown", offer: null, visible: false, phase: { step: "offer" }, error: null });
    vi.mocked(listenToPlayer).mockResolvedValue(() => {});
    vi.mocked(listenToLibrary).mockResolvedValue(() => {});
    vi.mocked(listenToImport).mockResolvedValue(() => {});
    vi.mocked(listenToTools).mockResolvedValue(() => {});
    vi.mocked(installer.status).mockResolvedValue({ state: "ready", offer: missing.offer });
    vi.mocked(player.snapshot).mockResolvedValue({ state: null, queue: null, position: null });
    vi.mocked(library.tracks).mockImplementation(pagesOf([]));
    vi.mocked(library.albums).mockImplementation(pagesOf([]));
    vi.mocked(library.artists).mockImplementation(pagesOf([]));
    vi.mocked(locations.suggest).mockResolvedValue(suggested);
    resetLocation(null);
    resetUpdates();
  });

  it("stays quiet until it knows where the library is", async () => {
    vi.mocked(locations.current).mockReturnValue(new Promise(() => {}));
    render(<App />);
    await flush();
    expect(screen.getAllByRole("status").map((region) => region.textContent)).toContain("Opening Spotless…");
    expect(screen.queryByRole("heading")).not.toBeInTheDocument();
    expect(listenToPlayer).not.toHaveBeenCalled();
  });

  it("chooses the folder at the first start, then opens the library and offers ffmpeg", async () => {
    vi.mocked(installer.status).mockResolvedValue(missing);
    vi.mocked(locations.current).mockResolvedValueOnce({ state: "notChosen", settingsLost: false });
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(locations.use).mockResolvedValue("opened");
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: "Welcome to Spotless" })).toBeInTheDocument();
    expect(await screen.findByText(suggested.path)).toBeInTheDocument();
    // Nothing that needs a library starts before one is open.
    for (const listen of [listenToPlayer, listenToLibrary, listenToImport, listenToTools, installer.status]) {
      expect(listen).not.toHaveBeenCalled();
    }
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
    expect(locations.use).toHaveBeenCalledWith(1);
    expect(locations.current).toHaveBeenCalledTimes(2);
    await flush();
    expect(listenToPlayer).toHaveBeenCalledOnce();
    expect(listenToTools).toHaveBeenCalledOnce();
    expect(screen.getByRole("dialog", { name: "Import needs FFmpeg" })).toBeInTheDocument();
    await settle();
  });

  it("offers a newer release before a library is open, and keeps the offer once it is", async () => {
    vi.mocked(updater.check).mockResolvedValue({ version: "0.2.0", notes: null, canInstall: true });
    vi.mocked(locations.current).mockResolvedValueOnce({ state: "notChosen", settingsLost: false });
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(locations.use).mockResolvedValue("opened");
    render(<App />);
    const notice = () => screen.getByRole("region", { name: "Spotless 0.2.0 is available." });
    await screen.findByRole("region", { name: "Spotless 0.2.0 is available." });
    expect(notice().closest(".screen")).not.toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "Start" }));
    await screen.findByRole("heading", { level: 1, name: "Spotless" });
    expect(notice().closest(".shell")).not.toBeNull();
    expect(notice().previousElementSibling).toBe(screen.getByRole("banner"));
    expect(updater.check).toHaveBeenCalledOnce();
    await settle();
  });

  it("gives the focus to the title of the first screen when the offer is put off there", async () => {
    vi.mocked(updater.check).mockResolvedValue({ version: "0.2.0", notes: null, canInstall: true });
    vi.mocked(locations.current).mockResolvedValue({ state: "notChosen", settingsLost: false });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Later" }));
    expect(screen.queryByRole("region", { name: "Spotless 0.2.0 is available." })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: "Welcome to Spotless" })).toHaveFocus();
    await flush();
  });

  it("does not ask for a newer release when that is turned off", async () => {
    localStorage.setItem("spotless.updates", "off");
    vi.mocked(locations.current).mockResolvedValue({ state: "notChosen", settingsLost: false });
    render(<App />);
    await flush();
    expect(updater.check).not.toHaveBeenCalled();
  });

  it("starts as usual when a newer release cannot be asked for", async () => {
    vi.mocked(updater.check).mockRejectedValue("updateCheckFailed");
    vi.mocked(listenToUpdates).mockRejectedValue(new Error("no events"));
    vi.mocked(locations.current).mockResolvedValue({ state: "notChosen", settingsLost: false });
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: "Welcome to Spotless" })).toBeInTheDocument();
    await flush();
    expect(updater.check).toHaveBeenCalledOnce();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.queryByRole("region", { name: /is available/ })).not.toBeInTheDocument();
  });

  it("moves the focus from the first-run screen to the list", async () => {
    vi.mocked(locations.current).mockResolvedValueOnce({ state: "notChosen", settingsLost: false });
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(locations.use).mockResolvedValue("opened");
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Start" }));
    await screen.findByRole("heading", { level: 1, name: "Spotless" });
    expect(document.activeElement).toBe(screen.getByRole("main"));
    await settle();
  });

  it("keeps the buttons and the edge of a window without a frame on every screen", async () => {
    const agent = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Windows NT 10.0; Win64; x64)");
    mockWindows("main");
    mockIPC(() => false, { shouldMockEvents: true });
    const answer = deferred<LibraryLocation>();
    vi.mocked(locations.current).mockReturnValueOnce(answer.promise);
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(locations.use).mockResolvedValue("opened");
    const top = () => screen.getByRole("group", { name: "Window" }).closest("[data-tauri-drag-region='deep']");
    const { unmount } = render(<App />);
    expect(top()).toHaveClass("title-bar");
    await act(async () => answer.resolve({ state: "notChosen", settingsLost: false }));
    fireEvent.click(await screen.findByRole("button", { name: "Start" }));
    await screen.findByRole("heading", { level: 1, name: "Spotless" });
    expect(top()).toBe(screen.getByRole("banner"));
    await settle();
    unmount();
    await settle();
    agent.mockRestore();
    clearMocks();
  });

  it("tries the recorded library again and opens it", async () => {
    vi.mocked(locations.current).mockResolvedValueOnce({ state: "failed", path: "E:\\Music", error: "libraryMissing" });
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(locations.retry).mockResolvedValue(null);
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: "The library did not open" })).toBeInTheDocument();
    expect(locations.suggest).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
    expect(locations.retry).toHaveBeenCalledOnce();
    await settle();
  });

  it("opens the main screen at once when the library is open", async () => {
    vi.mocked(locations.current).mockResolvedValue(open);
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
    expect(locations.suggest).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(document.body);
    await settle();
  });

  it("shows an error in place of a screen that cannot be rendered", async () => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(library.albums).mockImplementation(pagesOf([{ ...album("al1"), id: null as unknown as string }]));
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: "This window ran into an error" })).toHaveFocus();
    log.mockRestore();
    await settle();
  });

  it("asks again when the location cannot be read", async () => {
    vi.mocked(locations.current).mockRejectedValueOnce("playerUnavailable");
    vi.mocked(locations.current).mockResolvedValue(open);
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: "Spotless could not start" })).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Something went wrong. Try again.");
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
    await settle();
  });
});
