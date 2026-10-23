// SPDX-License-Identifier: GPL-3.0-or-later
import { fireEvent, render, screen } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { player, type TrackSummary } from "../../ipc/player";
import { useLibraryStore } from "../../state/library";
import { formatQuality, TrackList } from "./TrackList";

vi.mock("../../ipc/player", () => ({ player: { playTracks: vi.fn() } }));

const base: TrackSummary = {
  id: "t1",
  title: "One",
  artists: ["Artist"],
  album: "Album",
  durationMs: 185_000,
  container: "flac",
  codec: "flac",
  bitrateKbps: null,
  sampleRateHz: 44_100,
  lossless: true,
};

function withTracks(tracks: TrackSummary[]) {
  useLibraryStore.setState({ status: "ready", tracks, byId: new Map(tracks.map((track) => [track.id, track])) });
}

describe("TrackList", () => {
  beforeEach(() => {
    vi.mocked(player.playTracks).mockResolvedValue(undefined);
    useLocaleStore.setState({ locale: "en" });
  });

  it("shows loading, unavailable and empty states", () => {
    useLibraryStore.setState({ status: "loading", tracks: [], byId: new Map() });
    const { rerender } = render(<TrackList />);
    expect(screen.getByText("Loading the library…")).toBeInTheDocument();
    useLibraryStore.setState({ status: "unavailable", problem: "other" });
    rerender(<TrackList />);
    expect(screen.getByRole("alert")).toHaveTextContent("The library could not be opened.");
    useLibraryStore.setState({ problem: "locked" });
    rerender(<TrackList />);
    expect(screen.getByRole("alert")).toHaveTextContent("open in another Spotless window");
    useLibraryStore.setState({ problem: "tooNew" });
    rerender(<TrackList />);
    expect(screen.getByRole("alert")).toHaveTextContent("newer version of Spotless");
    withTracks([]);
    rerender(<TrackList />);
    expect(screen.getByRole("heading", { name: "Your library is empty" })).toBeInTheDocument();
  });

  it("plays the whole list starting at the chosen track", () => {
    withTracks([base, { ...base, id: "t2", title: "Two" }]);
    render(<TrackList />);
    fireEvent.click(screen.getByRole("button", { name: "Play Two" }));
    expect(player.playTracks).toHaveBeenCalledWith(["t1", "t2"], 1);
  });

  it("renders titles as text, never as markup", () => {
    withTracks([{ ...base, title: "<img src=x onerror=alert(1)>" }]);
    const { container } = render(<TrackList />);
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
  });

  it("describes the real codec and quality in the interface language", () => {
    const mp3 = { ...base, codec: "mp3", lossless: false, bitrateKbps: 192, sampleRateHz: 48_000 };
    expect(formatQuality(base, "en")).toBe("FLAC 44.1 kHz");
    expect(formatQuality(mp3, "en")).toBe("MP3 192 kbps 48 kHz");
    expect(formatQuality(base, "ru")).toBe("FLAC 44,1 кГц");
    expect(formatQuality(mp3, "ru")).toBe("MP3 192 кбит/с 48 кГц");
  });
});
