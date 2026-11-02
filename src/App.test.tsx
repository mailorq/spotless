// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen } from "@testing-library/react";
import { App } from "./App";
import { useLocaleStore } from "./i18n";
import { listenToImport } from "./ipc/import";
import { library, listenToLibrary } from "./ipc/library";
import { listenToPlayer, player } from "./ipc/player";
import { useBrowseStore } from "./state/browse";
import { useAlbums, useArtists } from "./state/library";
import { album, pagesOf, settle, tracks } from "./test-fixtures";

vi.mock("./ipc/player", () => ({
  MAX_QUEUE: 100_000,
  listenToPlayer: vi.fn(),
  player: { snapshot: vi.fn(), toggle: vi.fn(), next: vi.fn(), previous: vi.fn(), playTracks: vi.fn() },
}));
vi.mock("./ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albums: vi.fn(), artists: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn() },
  listenToLibrary: vi.fn(),
}));
vi.mock("./ipc/import", () => ({
  importer: { chooseFolder: vi.fn(), scan: vi.fn(), start: vi.fn(), cancel: vi.fn() },
  listenToImport: vi.fn(),
}));

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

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

describe("App", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    Reflect.deleteProperty(window, "matchMedia");
    useLocaleStore.setState({ locale: "en" });
    useBrowseStore.setState({ view: { kind: "all" } });
    useAlbums.setState({ items: [], complete: false, source: null });
    useArtists.setState({ items: [], complete: false, source: null });
    vi.mocked(listenToPlayer).mockResolvedValue(() => {});
    vi.mocked(listenToLibrary).mockResolvedValue(() => {});
    vi.mocked(listenToImport).mockResolvedValue(() => {});
    vi.mocked(player.snapshot).mockResolvedValue({ state: null, queue: null, position: null });
    vi.mocked(player.toggle).mockResolvedValue(undefined);
    vi.mocked(library.tracks).mockImplementation(pagesOf([]));
    vi.mocked(library.albums).mockImplementation(pagesOf([]));
    vi.mocked(library.artists).mockImplementation(pagesOf([]));
  });

  it("renders the application title as a level 1 heading", async () => {
    render(<App />);
    expect(screen.getByRole("heading", { level: 1, name: "Spotless" })).toBeInTheDocument();
    await settle();
  });

  it("connects to the player, the library and the import on start", async () => {
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Your library is empty" })).toBeInTheDocument();
    expect(listenToPlayer).toHaveBeenCalledOnce();
    expect(listenToLibrary).toHaveBeenCalledOnce();
    expect(listenToImport).toHaveBeenCalledOnce();
    expect(library.tracks).toHaveBeenCalledWith(500, 0);
    expect(library.albums).toHaveBeenCalledWith(500, 0);
    expect(library.artists).toHaveBeenCalledWith(500, 0);
  });

  it("stops listening when it unmounts", async () => {
    const stops = [vi.fn(), vi.fn(), vi.fn()];
    vi.mocked(listenToPlayer).mockResolvedValue(stops[0]!);
    vi.mocked(listenToLibrary).mockResolvedValue(stops[1]!);
    vi.mocked(listenToImport).mockResolvedValue(stops[2]!);
    const { unmount } = render(<App />);
    await flush();
    unmount();
    stops.forEach((stop) => expect(stop).toHaveBeenCalledOnce());
  });

  it("puts the regions in the order library, list, queue, player", async () => {
    render(<App />);
    await flush();
    const order = [
      screen.getByRole("navigation", { name: "Library" }),
      screen.getByRole("main"),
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

  it("switches the language of the whole interface", async () => {
    render(<App />);
    await flush();
    fireEvent.change(screen.getByRole("combobox", { name: "Language" }), { target: { value: "ru" } });
    expect(await screen.findByRole("heading", { name: "Медиатека пуста" })).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("ru");
  });

  it("hides and shows the queue", async () => {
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

  it("toggles playback with the space key outside of controls", async () => {
    render(<App />);
    fireEvent.keyDown(document.body, { key: " " });
    expect(player.toggle).toHaveBeenCalledOnce();
    fireEvent.keyDown(screen.getByRole("combobox", { name: "Theme" }), { key: " " });
    expect(player.toggle).toHaveBeenCalledOnce();
    await settle();
  });
});
