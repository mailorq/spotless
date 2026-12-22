// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { shortcutFor } from "../../app/shortcuts";
import { library } from "../../ipc/library";
import { player } from "../../ipc/player";
import { useBrowseStore, useTrackList } from "../../state/browse";
import { useNoticeStore } from "../../state/notices";
import { usePlayerStore } from "../../state/player";
import { pagesOf, settle, track, tracks } from "../../test-fixtures";
import { formatTime } from "../player/time";
import { TrackList } from "./TrackList";

vi.mock("../../ipc/player", () => ({
  MAX_QUEUE: 100_000,
  player: { playList: vi.fn(), playTracks: vi.fn(), playNext: vi.fn(), enqueue: vi.fn(), toggle: vi.fn() },
}));
vi.mock("../../ipc/library", () => ({ MAX_PAGE: 500, library: { tracks: vi.fn() } }));
/** Every row formats its duration once per render. */
vi.mock("../player/time", () => ({ formatTime: vi.fn(() => "3:00") }));

async function showTracks(items: ReturnType<typeof tracks>) {
  const source = pagesOf(items);
  vi.mocked(library.tracks).mockImplementation(source);
  act(() => useBrowseStore.getState().open({ kind: "all" }));
  await settle();
  render(<TrackList />);
  return source;
}

const row = (id: string) => screen.getByText(`Track ${id}`).closest<HTMLElement>('[role="row"]')!;
const selected = () =>
  screen
    .getAllByRole("row", { selected: true })
    .map((item) => item.querySelector(".tracks__title")!.textContent!.replace("Track ", ""))
    .join(" ");
const noneSelected = () => screen.queryAllByRole("row", { selected: true }).length === 0;
const focused = () => document.activeElement?.querySelector(".tracks__title")?.textContent;

function press(key: string, options: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options });
  act(() => void document.activeElement!.dispatchEvent(event));
  return event;
}

describe("selecting rows", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    usePlayerStore.setState({ state: null, queue: null });
    useNoticeStore.setState({ notice: null, announcement: null });
    for (const command of [player.playList, player.playTracks, player.playNext, player.enqueue]) {
      vi.mocked(command).mockResolvedValue(undefined);
    }
  });
  afterEach(settle);

  it("selects with a click, adds with Ctrl or Cmd and takes a range with Shift", async () => {
    await showTracks(tracks(10));
    expect(screen.getByRole("grid")).toHaveAttribute("aria-multiselectable", "true");
    expect(noneSelected()).toBe(true);
    fireEvent.click(row("t2"));
    expect(selected()).toBe("t2");
    fireEvent.click(row("t5"), { ctrlKey: true });
    fireEvent.click(row("t0"), { metaKey: true });
    expect(selected()).toBe("t0 t2 t5");
    fireEvent.click(row("t2"), { ctrlKey: true });
    expect(selected()).toBe("t0 t5");
    fireEvent.click(row("t4"));
    fireEvent.click(row("t6"), { shiftKey: true });
    expect(selected()).toBe("t4 t5 t6");
    fireEvent.click(row("t3"), { shiftKey: true });
    expect(selected()).toBe("t3 t4");
  });

  it("leaves the selection alone when a button of a row is used, and never plays with a modifier", async () => {
    await showTracks(tracks(5));
    fireEvent.click(row("t1"));
    fireEvent.click(screen.getByRole("button", { name: "Play Track t3" }));
    expect(selected()).toBe("t1");
    expect(player.playList).toHaveBeenCalledOnce();
    fireEvent.doubleClick(row("t2"), { ctrlKey: true });
    fireEvent.doubleClick(row("t2"), { shiftKey: true });
    expect(player.playList).toHaveBeenCalledOnce();
  });

  it("selects along with the arrow keys, extends with Shift and only moves with Ctrl", async () => {
    await showTracks(tracks(10));
    act(() => row("t0").focus());
    press("ArrowDown", { shiftKey: true });
    expect(selected()).toBe("t0 t1");
    press("ArrowDown", { shiftKey: true });
    expect(selected()).toBe("t0 t1 t2");
    press("ArrowUp", { shiftKey: true });
    expect(selected()).toBe("t0 t1");
    press("ArrowDown", { ctrlKey: true });
    press("ArrowDown", { ctrlKey: true });
    expect(selected()).toBe("t0 t1");
    expect(focused()).toBe("Track t3");
    press("ArrowDown");
    expect(selected()).toBe("t4");
    press("End", { shiftKey: true });
    expect(selected()).toBe("t4 t5 t6 t7 t8 t9");
  });

  it("toggles the focused row with Ctrl+Space and leaves plain Space to the player", async () => {
    await showTracks(tracks(5));
    act(() => row("t1").focus());
    const toggle = press(" ", { ctrlKey: true });
    expect(selected()).toBe("t1");
    expect(toggle.defaultPrevented).toBe(true);
    expect(shortcutFor(toggle)).toBeNull();
    press(" ", { ctrlKey: true });
    expect(noneSelected()).toBe(true);
    const space = press(" ");
    expect(space.defaultPrevented).toBe(false);
    expect(noneSelected()).toBe(true);
  });

  it("clears with Escape, and leaves Escape alone when there is nothing to clear", async () => {
    await showTracks(tracks(5));
    act(() => row("t1").focus());
    press("ArrowDown");
    expect(press("Escape").defaultPrevented).toBe(true);
    expect(noneSelected()).toBe(true);
    expect(focused()).toBe("Track t2");
    expect(press("Escape").defaultPrevented).toBe(false);
  });

  it("selects the whole list with Ctrl+A, also on a keyboard with other letters", async () => {
    const source = await showTracks(tracks(1200));
    act(() => row("t0").focus());
    const event = press("\u0444", { code: "KeyA", ctrlKey: true });
    expect(event.defaultPrevented).toBe(true);
    expect(screen.getByText("Selecting all tracks…")).toBeInTheDocument();
    await act(async () => {
      await vi.waitFor(() => expect(useTrackList.getState().complete).toBe(true));
    });
    expect(source).toHaveBeenCalledTimes(3);
    expect(screen.getByText("1,200 tracks selected")).toBeInTheDocument();
    press("q", { code: "KeyA", ctrlKey: true });
    press("Escape");
    press("q", { code: "KeyA", ctrlKey: true });
    expect(noneSelected()).toBe(true);
  });

  it("reads the count out once it rests, and only for more than one row", async () => {
    await showTracks(tracks(10));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      act(() => row("t0").focus());
      press("ArrowDown", { shiftKey: true });
      act(() => vi.advanceTimersByTime(300));
      press("ArrowDown", { shiftKey: true });
      act(() => vi.advanceTimersByTime(300));
      expect(useNoticeStore.getState().announcement).toBeNull();
      act(() => vi.advanceTimersByTime(300));
      expect(useNoticeStore.getState().announcement).toMatchObject({ text: "3 tracks selected" });
      press("ArrowDown");
      expect(screen.queryByText(/tracks? selected/)).not.toBeInTheDocument();
      act(() => vi.advanceTimersByTime(1000));
      expect(useNoticeStore.getState().announcement).toMatchObject({ text: "" });
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not read the count over what was said since the selection changed", async () => {
    await showTracks(tracks(10));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      act(() => row("t0").focus());
      press("ArrowDown", { shiftKey: true });
      act(() => void useNoticeStore.getState().announce("Moved 2 tracks to position 3"));
      act(() => vi.advanceTimersByTime(1000));
      press("Escape");
      expect(useNoticeStore.getState().announcement).toMatchObject({ text: "Moved 2 tracks to position 3" });
    } finally {
      vi.useRealTimers();
    }
  });

  it("opens the menu for the selection when the row belongs to it, else for that row", async () => {
    await showTracks([track("a", { albumId: "al1", album: "Album" }), track("b"), track("c"), track("d")]);
    fireEvent.click(row("c"));
    fireEvent.click(row("a"), { ctrlKey: true });
    fireEvent.contextMenu(row("a"));
    const menu = screen.getByRole("menu", { name: "Actions for 2 tracks" });
    expect(within(menu).getByText("2 tracks selected")).toBeInTheDocument();
    expect(within(menu).queryByRole("menuitem", { name: "Go to album" })).not.toBeInTheDocument();
    expect(within(menu).queryByRole("menuitem", { name: "Track details" })).not.toBeInTheDocument();
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Play" }));
    expect(player.playTracks).toHaveBeenCalledWith(["a", "c"], 0);
    expect(player.playList).not.toHaveBeenCalled();

    fireEvent.contextMenu(row("a"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Play next" }));
    expect(player.playNext).toHaveBeenCalledWith(["a", "c"]);
    fireEvent.contextMenu(row("c"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Add to queue" }));
    expect(player.enqueue).toHaveBeenCalledWith(["a", "c"]);

    fireEvent.contextMenu(row("d"));
    expect(selected()).toBe("d");
    expect(screen.getByRole("menu", { name: "Actions for Track d" })).toBeInTheDocument();
  });

  it("closes the menu when its rows are gone", async () => {
    await showTracks(tracks(3));
    fireEvent.contextMenu(row("t1"));
    act(() => useTrackList.getState().edit((rows) => rows.filter(({ id }) => id !== "t1")));
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  });

  it("renders only the rows whose selection changed", async () => {
    await showTracks(tracks(30));
    fireEvent.click(row("t1"));
    vi.mocked(formatTime).mockClear();
    fireEvent.click(row("t2"), { ctrlKey: true });
    expect(vi.mocked(formatTime).mock.calls.length).toBeLessThanOrEqual(2);
    vi.mocked(formatTime).mockClear();
    press("Escape");
    act(() => row("t1").focus());
    vi.mocked(formatTime).mockClear();
    act(() => useTrackList.setState({ loading: true }));
    expect(formatTime).not.toHaveBeenCalled();
  });
});
