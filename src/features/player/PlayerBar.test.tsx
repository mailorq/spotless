// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useKeptFocus } from "../../app/keptFocus";
import { useLocaleStore } from "../../i18n";
import { player, type PlayerState } from "../../ipc/player";
import { useLibraryStore } from "../../state/library";
import { usePlayerStore, usePositionStore } from "../../state/player";
import { PlayerBar } from "./PlayerBar";
import { VOLUME_SEND_INTERVAL_MS } from "./VolumeControl";

vi.mock("../../ipc/player", () => ({
  player: {
    toggle: vi.fn(),
    next: vi.fn(),
    previous: vi.fn(),
    seek: vi.fn(),
    setVolume: vi.fn(),
    setRepeat: vi.fn(),
    setShuffle: vi.fn(),
  },
}));

const playing: PlayerState = {
  status: "playing",
  current: { entryId: 1, trackId: "t1" },
  durationMs: 200_000,
  volume: 0.5,
  repeat: "off",
  shuffle: false,
  error: null,
};

function renderBar() {
  return render(<PlayerBar queueOpen={false} onToggleQueue={() => {}} />);
}

describe("PlayerBar", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockConvertFileSrc("windows");
    for (const command of [
      player.toggle,
      player.next,
      player.previous,
      player.seek,
      player.setVolume,
      player.setRepeat,
      player.setShuffle,
    ]) {
      vi.mocked(command).mockResolvedValue(undefined);
    }
    useLocaleStore.setState({ locale: "en" });
    usePlayerStore.setState({ state: playing, queue: null });
    usePositionStore.setState({ positionMs: 61_000, durationMs: 200_000 });
    useLibraryStore.setState({
      byId: new Map([
        [
          "t1",
          {
            id: "t1",
            title: "Morning",
            artists: ["A", "B"],
            album: null,
            albumId: null,
            trackNumber: null,
            discNumber: null,
            durationMs: 200_000,
            container: "flac",
            codec: "flac",
            bitrateKbps: null,
            sampleRateHz: 44100,
            lossless: true,
            cover: "c1",
          },
        ],
      ]),
    });
  });

  it("shows the current track and sends the transport commands", () => {
    const { container } = renderBar();
    expect(screen.getByText("Morning")).toBeInTheDocument();
    expect(container.querySelector(".cover img")).toHaveAttribute("src", "http://cover.localhost/c1-small");
    expect(screen.getByText("A, B")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    fireEvent.click(screen.getByRole("button", { name: "Next track" }));
    fireEvent.click(screen.getByRole("button", { name: "Previous track" }));
    expect(player.toggle).toHaveBeenCalledOnce();
    expect(player.next).toHaveBeenCalledOnce();
    expect(player.previous).toHaveBeenCalledOnce();
  });

  it("cycles the repeat mode and toggles shuffle", () => {
    renderBar();
    fireEvent.click(screen.getByRole("button", { name: "Repeat is off" }));
    expect(player.setRepeat).toHaveBeenCalledWith("all");
    const shuffle = screen.getByRole("button", { name: "Shuffle" });
    expect(shuffle).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(shuffle);
    expect(player.setShuffle).toHaveBeenCalledWith(true);
  });

  it("seeks when the slider is released and describes the position", () => {
    renderBar();
    const slider = screen.getByRole("slider", { name: "Position" });
    expect(slider).toHaveAttribute("aria-valuetext", "1:01 of 3:20");
    fireEvent.change(slider, { target: { value: "120000" } });
    expect(player.seek).not.toHaveBeenCalled();
    fireEvent.pointerUp(slider);
    expect(player.seek).toHaveBeenCalledWith(120_000);
  });

  it("follows position updates", () => {
    renderBar();
    act(() => usePositionStore.setState({ positionMs: 125_000, durationMs: 200_000 }));
    const slider = screen.getByRole("slider", { name: "Position" });
    expect(slider).toHaveAttribute("aria-valuetext", "2:05 of 3:20");
    expect(slider.style.getPropertyValue("--fill")).toBe("0.625");
    act(() => usePositionStore.setState({ positionMs: 0, durationMs: null }));
    expect(slider.style.getPropertyValue("--fill")).toBe("0");
  });

  it("sets the volume", () => {
    renderBar();
    const slider = screen.getByRole("slider", { name: "Volume" });
    expect(slider).toHaveValue("50");
    fireEvent.change(slider, { target: { value: "20" } });
    expect(player.setVolume).toHaveBeenCalledWith(0.2);
  });

  it("announces playback errors and disables transport without a track", () => {
    usePlayerStore.setState({ state: { ...playing, current: null, status: "stopped", error: "deviceUnavailable" } });
    renderBar();
    expect(screen.getByRole("status")).toHaveTextContent("No audio output device is available");
    expect(screen.getByRole("button", { name: "Play" })).toBeDisabled();
    expect(screen.getByText("Nothing is playing")).toBeInTheDocument();
  });

  it("keeps the focus in the player when the playback ends and disables the button that had it", async () => {
    function Player() {
      useKeptFocus();
      return <PlayerBar queueOpen={false} onToggleQueue={() => {}} />;
    }
    render(<Player />);
    act(() => screen.getByRole("button", { name: "Previous track" }).focus());
    await act(async () => usePlayerStore.setState({ state: { ...playing, status: "stopped", current: null }, queue: null }));
    expect(screen.getByRole("button", { name: "Previous track" })).toBeDisabled();
    expect(screen.getByRole("region", { name: "Player" })).toHaveFocus();
  });

  it("keeps play and next available when a finished queue still holds entries", () => {
    usePlayerStore.setState({
      state: { ...playing, current: null, status: "stopped" },
      queue: {
        current: null,
        upcoming: [
          { entryId: 1, trackId: "t1" },
          { entryId: 2, trackId: "t2" },
        ],
        upcomingTotal: 2,
      },
    });
    renderBar();
    expect(screen.getByRole("button", { name: "Play" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Next track" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Previous track" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    expect(player.toggle).toHaveBeenCalledOnce();
  });

  it("disables the position slider once the engine reports no duration", () => {
    renderBar();
    expect(screen.getByRole("slider", { name: "Position" })).toBeEnabled();
    act(() => usePositionStore.setState({ positionMs: 0, durationMs: null }));
    expect(screen.getByRole("slider", { name: "Position" })).toBeDisabled();
  });

  it("explains when the player is unavailable", () => {
    usePlayerStore.setState({ state: null });
    renderBar();
    expect(screen.getByText("Playback is unavailable")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Shuffle" })).toBeDisabled();
  });

  it("limits how often a volume drag reaches the player and always sends the last value", () => {
    vi.useFakeTimers();
    try {
      renderBar();
      const slider = screen.getByRole("slider", { name: "Volume" });
      for (const value of [10, 20, 30, 40, 55]) {
        fireEvent.change(slider, { target: { value: String(value) } });
      }
      expect(player.setVolume).toHaveBeenCalledTimes(1);
      expect(player.setVolume).toHaveBeenLastCalledWith(0.1);
      act(() => vi.advanceTimersByTime(VOLUME_SEND_INTERVAL_MS));
      expect(player.setVolume).toHaveBeenCalledTimes(2);
      expect(player.setVolume).toHaveBeenLastCalledWith(0.55);
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps sending volume changes when the wall clock moves back", () => {
    vi.useFakeTimers();
    try {
      renderBar();
      const slider = screen.getByRole("slider", { name: "Volume" });
      fireEvent.change(slider, { target: { value: "30" } });
      vi.setSystemTime(Date.now() - 3_600_000);
      act(() => vi.advanceTimersByTime(VOLUME_SEND_INTERVAL_MS * 2));
      fireEvent.change(slider, { target: { value: "70" } });
      expect(player.setVolume).toHaveBeenLastCalledWith(0.7);
    } finally {
      vi.useRealTimers();
    }
  });

  it("labels every icon button and shows the name as a tooltip", () => {
    renderBar();
    for (const name of ["Shuffle", "Previous track", "Pause", "Next track", "Repeat is off", "Show the queue"]) {
      expect(screen.getByRole("button", { name })).toHaveAttribute("title", name);
    }
  });

  it("moves the volume into a popup on narrow windows", () => {
    render(<PlayerBar queueOpen={false} onToggleQueue={() => {}} compact />);
    expect(screen.queryByRole("slider", { name: "Volume" })).not.toBeInTheDocument();
    const button = screen.getByRole("button", { name: "Volume" });
    fireEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    const slider = screen.getByRole("slider", { name: "Volume" });
    expect(document.activeElement).toBe(slider);
    fireEvent.change(slider, { target: { value: "30" } });
    expect(player.setVolume).toHaveBeenCalledWith(0.3);
    fireEvent.keyDown(slider, { key: "Escape" });
    expect(screen.queryByRole("slider", { name: "Volume" })).not.toBeInTheDocument();
    expect(document.activeElement).toBe(button);
    fireEvent.click(button);
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("slider", { name: "Volume" })).not.toBeInTheDocument();
  });
});
