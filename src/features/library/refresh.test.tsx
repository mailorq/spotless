// SPDX-License-Identifier: GPL-3.0-or-later
import { act, render, screen } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { library } from "../../ipc/library";
import { refreshLibrary, useBrowseStore } from "../../state/browse";
import { useAlbums, useArtists } from "../../state/library";
import { album, artist, pagesOf, settle, track } from "../../test-fixtures";
import { LibraryPanel } from "./LibraryPanel";
import { TrackList } from "./TrackList";

vi.mock("../../ipc/player", () => ({
  MAX_QUEUE: 100_000,
  player: { playTracks: vi.fn(), playNext: vi.fn(), enqueue: vi.fn(), toggle: vi.fn() },
}));
vi.mock("../../ipc/library", () => ({
  MAX_PAGE: 500,
  library: { tracks: vi.fn(), albumTracks: vi.fn(), artistTracks: vi.fn(), albums: vi.fn(), artists: vi.fn() },
  listenToLibrary: vi.fn(),
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => (resolve = done));
  return { promise, resolve };
}

describe("library refresh after an import", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLocaleStore.setState({ locale: "en" });
  });

  it("keeps the keyboard focus in an open album while it loads again", async () => {
    const items = [1, 2, 3].map((n) => track(`t${n}`, { albumId: "a1", album: "A", trackNumber: n }));
    vi.mocked(library.albumTracks).mockImplementation((_, limit, offset) => pagesOf(items)(limit, offset));
    act(() =>
      useBrowseStore.getState().open({
        kind: "album",
        album: { id: "a1", title: "A", artist: null, year: null, trackCount: 3 },
      }),
    );
    render(<TrackList />);
    await settle();
    const row = screen.getAllByRole("row").find((element) => element.getAttribute("tabindex") === "0")!;
    act(() => row.focus());

    const page = deferred<ReturnType<typeof track>[]>();
    vi.mocked(library.albumTracks).mockReturnValue(page.promise);
    let refreshed!: Promise<void>;
    act(() => {
      refreshed = refreshLibrary();
    });
    expect(document.activeElement).toBe(row);
    await act(async () => {
      page.resolve([...items, track("t4", { albumId: "a1", album: "A", trackNumber: 4 })]);
      await refreshed;
    });
    await settle();
    expect(document.activeElement?.getAttribute("role")).toBe("row");
    expect(document.activeElement).not.toBe(document.body);
  });

  it("keeps the artists in the library panel while the albums load again", async () => {
    await act(async () => {
      await useAlbums.getState().open(pagesOf([album("al1")]));
      await useArtists.getState().open(pagesOf([artist("ar1", { name: "Solo" })]));
    });
    render(<LibraryPanel collapsed={false} />);
    await settle();
    const solo = screen.getByRole("option", { name: "Solo, Artist" });
    act(() => solo.focus());

    const page = deferred<ReturnType<typeof album>[]>();
    act(() => useAlbums.setState({ source: vi.fn(() => page.promise) }));
    let refreshed!: Promise<void>;
    act(() => {
      refreshed = useAlbums.getState().refresh();
    });
    expect(screen.getByRole("option", { name: "Solo, Artist" })).toBe(solo);
    expect(document.activeElement).toBe(solo);
    await act(async () => {
      page.resolve([album("al1", { trackCount: 8 })]);
      await refreshed;
    });
    await settle();
    expect(useAlbums.getState().items[0]?.trackCount).toBe(8);
    expect(screen.getByRole("option", { name: "Solo, Artist" })).toBeInTheDocument();
  });
});
