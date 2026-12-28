// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen } from "@testing-library/react";
import { library } from "../../ipc/library";
import { type PlaylistEntry, playlists } from "../../ipc/playlists";
import { useBrowseStore, useTrackList } from "../../state/browse";
import { useNoticeStore } from "../../state/notices";
import { entries, pagesOf, playlist, settle, track, tracks } from "../../test-fixtures";
import { formatTime } from "../player/time";
import { TrackList } from "./TrackList";
import { scrollSpeed } from "./useRowDrag";

vi.mock("../../ipc/player", () => ({ MAX_QUEUE: 100_000, player: { playList: vi.fn(() => Promise.resolve()) } }));
vi.mock("../../ipc/library", () => ({ MAX_PAGE: 500, library: { tracks: vi.fn() } }));
vi.mock("../../ipc/playlists", () => ({ playlists: { list: vi.fn(), tracks: vi.fn(), move: vi.fn() } }));
/** Every row formats its duration once per render. */
vi.mock("../player/time", () => ({ formatTime: vi.fn(() => "3:00") }));

/** The list as it is laid out here: rows of 56 px from y = 100, 720 px of them in sight below the column headings. */
const ROW = 56;
const TOP = 100;
const HEAD = 36;
const scroller = () => document.querySelector<HTMLElement>(".view__scroller")!;
const line = () => document.querySelector<HTMLElement>(".tracks__drop");
const chip = () => document.querySelector<HTMLElement>(".drag-chip");
const rowAt = (index: number) => document.querySelector<HTMLElement>(`[role="row"][data-index="${index}"]`)!;
const shown = () => useTrackList.getState().items.map((row) => row.track.id).join("");
const selected = () =>
  screen.queryAllByRole("row", { selected: true }).map((row) => row.querySelector(".tracks__title")!.textContent);
/** The middle of a row, counted from the top of the list as it is scrolled now. */
const middle = (index: number) => TOP + index * ROW + ROW / 2 - scroller().scrollTop;

function grab(index: number, init: PointerEventInit = {}) {
  fireEvent.pointerDown(rowAt(index), { button: 0, pointerId: 1, clientX: 50, clientY: middle(index), ...init });
}
const point = (clientY: number, clientX = 50) => fireEvent.pointerMove(window, { pointerId: 1, clientX, clientY });
function release() {
  fireEvent.pointerUp(window, { pointerId: 1 });
  // The browser sends it right after the release, to the row under the pointer.
  fireEvent.click(rowAt(0));
}

async function showPlaylist(items: PlaylistEntry[]) {
  vi.mocked(playlists.tracks).mockImplementation(async (_, limit, offset) => items.slice(offset, offset + limit));
  act(() =>
    useBrowseStore.getState().open({ kind: "playlist", playlist: playlist("pl1", { trackCount: items.length }) }),
  );
  render(<TrackList />);
  await settle();
}
const letters = (text: string) => entries([...text].map((id) => track(id)));

beforeEach(() => {
  vi.clearAllMocks();
  useNoticeStore.setState({ notice: null, announcement: null });
  vi.mocked(playlists.move).mockResolvedValue(null);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (this.classList.contains("view__scroller")) return new DOMRect(0, TOP - HEAD, 800, HEAD + 720);
    if (this.classList.contains("virtual")) return new DOMRect(0, TOP - scroller().scrollTop, 800, 0);
    return new DOMRect();
  });
});
afterEach(async () => {
  vi.restoreAllMocks();
  await settle();
});

describe("dragging rows of a playlist", () => {
  it("moves the grabbed row to the line and keeps the focus on it", async () => {
    await showPlaylist(letters("abcde"));
    grab(3);
    point(middle(3) - 20);
    expect(chip()).toHaveTextContent("Track d");
    point(middle(1) - 20);
    expect(line()).toHaveStyle({ transform: `translateY(${ROW}px)` });
    expect(chip()).toHaveStyle({ transform: `translate(50px, ${middle(1) - 20}px)` });
    release();
    expect(shown()).toBe("adbce");
    await settle();
    expect(playlists.move).toHaveBeenCalledExactlyOnceWith("pl1", [4], 2);
    expect(document.activeElement).toBe(rowAt(1));
    expect(selected()).toEqual(["Track d"]);
    expect(useNoticeStore.getState().announcement?.text).toBe("Moved to position 2 of 5");
    expect(line()).toBeNull();
    expect(chip()).toBeNull();
  });

  it("takes the whole selection when the grabbed row belongs to it", async () => {
    await showPlaylist(letters("abcdef"));
    fireEvent.click(rowAt(0));
    fireEvent.click(rowAt(2), { ctrlKey: true });
    grab(2);
    point(middle(5));
    expect(chip()).toHaveTextContent("2 tracks");
    point(middle(5) + 20);
    release();
    expect(shown()).toBe("bdefac");
    await settle();
    expect(playlists.move).toHaveBeenCalledWith("pl1", [1, 3], null);
  });

  it("stays a click until the pointer has moved a few pixels", async () => {
    await showPlaylist(letters("abc"));
    grab(1);
    point(middle(1) + 3);
    expect(chip()).toBeNull();
    fireEvent.pointerUp(window, { pointerId: 1 });
    fireEvent.click(rowAt(1));
    expect(selected()).toEqual(["Track b"]);
    expect(playlists.move).not.toHaveBeenCalled();
  });

  it("draws no line and sends nothing where the rows are already", async () => {
    await showPlaylist(letters("abcd"));
    grab(1);
    point(middle(1) + 10);
    expect(line()).toBeNull();
    point(middle(1) - 10);
    expect(line()).toBeNull();
    release();
    expect(playlists.move).not.toHaveBeenCalled();
    expect(shown()).toBe("abcd");
  });

  it("is cancelled by Escape, and the button that is still down selects nothing when it comes up", async () => {
    await showPlaylist(letters("abcd"));
    grab(3);
    point(middle(0));
    fireEvent.keyDown(rowAt(3), { key: "Escape" });
    expect(chip()).toBeNull();
    expect(selected()).toEqual(["Track d"]);
    release();
    expect(selected()).toEqual(["Track d"]);
    expect(playlists.move).not.toHaveBeenCalled();
    await settle();
    fireEvent.click(rowAt(1));
    expect(selected()).toEqual(["Track b"]);
  });

  it("ends without a move when the system takes the pointer or the window loses the focus", async () => {
    await showPlaylist(letters("abcd"));
    for (const interrupt of [() => fireEvent.pointerCancel(window, { pointerId: 1 }), () => fireEvent.blur(window)]) {
      grab(3);
      point(middle(0));
      interrupt();
      expect(chip()).toBeNull();
      point(middle(2));
      expect(chip()).toBeNull();
    }
    expect(playlists.move).not.toHaveBeenCalled();
  });

  it("drops nothing beside the list", async () => {
    await showPlaylist(letters("abcd"));
    grab(3);
    point(middle(0) - 20);
    expect(line()).not.toBeNull();
    point(middle(0) - 20, 900);
    expect(line()).toBeNull();
    expect(chip()).not.toBeNull();
    release();
    expect(playlists.move).not.toHaveBeenCalled();
  });

  it("takes a pointer above or below the list for the nearest row in sight", async () => {
    await showPlaylist(entries(tracks(100)));
    grab(0);
    point(2000);
    // 720 px of rows are in sight.
    expect(line()).toHaveStyle({ transform: `translateY(${13 * ROW}px)` });
    release();
    await settle();
    expect(playlists.move).toHaveBeenLastCalledWith("pl1", [1], 14);
  });

  it("does not start with another button, a finger, a key held down or on a button of the row", async () => {
    await showPlaylist(letters("abcd"));
    for (const init of [{ button: 2 }, { pointerType: "touch" }, { ctrlKey: true }, { shiftKey: true }]) {
      grab(3, init);
      point(middle(0));
      expect(chip()).toBeNull();
    }
    fireEvent.pointerDown(screen.getByRole("button", { name: "Play Track d" }), { button: 0, pointerId: 1 });
    point(middle(0));
    expect(chip()).toBeNull();
  });

  it("does not take the last loaded row for the end while more rows follow", async () => {
    await showPlaylist(entries(tracks(600)));
    act(() => useTrackList.setState({ loading: true }));
    grab(0);
    scroller().scrollTop = 495 * ROW;
    point(middle(499) + 20);
    expect(line()).toBeNull();
    point(middle(504));
    expect(line()).toBeNull();
    point(middle(499) - 20);
    expect(line()).toHaveStyle({ transform: `translateY(${499 * ROW}px)` });
    point(middle(504));
    release();
    expect(playlists.move).not.toHaveBeenCalled();
    act(() => useTrackList.setState({ loading: false }));
  });

  it("scrolls near the edges and follows the rows that come under the pointer", async () => {
    const frames = new Map<number, FrameRequestCallback>();
    let last = 0;
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((callback) => {
      frames.set((last += 1), callback);
      return last;
    });
    vi.spyOn(window, "cancelAnimationFrame").mockImplementation((id) => void frames.delete(id));
    const paint = (now: number) => {
      const due = [...frames.values()];
      frames.clear();
      for (const run of due) run(now);
    };
    await showPlaylist(entries(tracks(100)));
    grab(0);
    point(TOP + 719);
    const before = line()?.style.transform;
    const start = performance.now();
    act(() => {
      for (let frame = 1; frame <= 60; frame += 1) paint(start + frame * 16);
    });
    expect(scroller().scrollTop).toBeGreaterThan(500);
    expect(line()?.style.transform).not.toBe(before);
    fireEvent.keyDown(window, { key: "Escape" });
    const stopped = scroller().scrollTop;
    act(() => paint(start + 2000));
    expect(scroller().scrollTop).toBe(stopped);
  });

  it("renders no row while the pointer moves", async () => {
    await showPlaylist(letters("abcdef"));
    fireEvent.click(rowAt(5));
    grab(5);
    point(middle(4));
    vi.mocked(formatTime).mockClear();
    point(middle(2));
    point(middle(0));
    expect(line()).toHaveStyle({ transform: `translateY(${ROW}px)` });
    expect(formatTime).not.toHaveBeenCalled();
    fireEvent.keyDown(window, { key: "Escape" });
  });

  it("does not drag rows of other views", async () => {
    vi.mocked(library.tracks).mockImplementation(pagesOf(tracks(4)));
    act(() => useBrowseStore.getState().open({ kind: "all" }));
    render(<TrackList />);
    await settle();
    grab(3);
    point(middle(0));
    expect(chip()).toBeNull();
  });
});

describe("speed of the scrolling", () => {
  it("grows towards both edges and is nothing in between", () => {
    expect(scrollSpeed(400, 100, 700)).toBe(0);
    expect(scrollSpeed(156, 100, 700)).toBe(0);
    expect(scrollSpeed(128, 100, 700)).toBeCloseTo(-0.6);
    expect(scrollSpeed(40, 100, 700)).toBe(-1.2);
    expect(scrollSpeed(900, 100, 700)).toBe(1.2);
  });
});
