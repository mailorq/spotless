// SPDX-License-Identifier: GPL-3.0-or-later
import { fireEvent, render, screen, within } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { player, type Entry } from "../../ipc/player";
import { useLibraryStore } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { QueuePanel, VISIBLE_UPCOMING } from "./QueuePanel";

vi.mock("../../ipc/player", () => ({ player: { remove: vi.fn() } }));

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
});
