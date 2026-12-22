// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, render, screen } from "@testing-library/react";
import { library, type TrackFacts } from "../../ipc/library";
import { useNoticeStore } from "../../state/notices";
import { deferred, track } from "../../test-fixtures";
import { TrackDetails } from "./TrackDetails";

vi.mock("../../ipc/library", () => ({ MAX_PAGE: 500, library: { trackFacts: vi.fn() } }));

const row = track("a", { title: "Morning", artists: ["Ann", "Bob"], album: "Dawn", albumId: "al1", trackNumber: 3 });

function facts(overrides: Partial<TrackFacts> = {}): TrackFacts {
  return {
    track: row,
    albumArtist: null,
    year: null,
    channels: null,
    sizeBytes: 5 * 1024 ** 2,
    addedAtMs: new Date(2026, 2, 9, 12).getTime(),
    ...overrides,
  };
}

/** The facts as they are read out, name and value. */
const shown = () =>
  Object.fromEntries(
    [...document.querySelectorAll(".facts__row")].map((fact) => [
      fact.querySelector("dt")?.textContent,
      fact.querySelector("dd")?.textContent,
    ]),
  );

const show = (track = row) => render(<TrackDetails track={track} onClose={() => {}} />);

describe("the details of a track", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    mockConvertFileSrc("windows");
    useNoticeStore.setState({ notice: null });
  });

  it("open with what the row knows and add the rest below when it is there", async () => {
    const answer = deferred<TrackFacts>();
    vi.mocked(library.trackFacts).mockReturnValue(answer.promise);
    show();
    expect(screen.getByRole("dialog", { name: "Track details" })).toHaveTextContent("Morning");
    const close = screen.getByRole("button", { name: "Close" });
    expect(close).toHaveFocus();
    const before = shown();
    expect(before).toMatchObject({ Artists: "Ann, Bob", Album: "Dawn", "Track number": "3", Duration: "3:05" });
    expect(before).not.toHaveProperty("Size");

    await act(async () => answer.resolve(facts({ albumArtist: "Various", year: 2001, channels: 2 })));
    expect(library.trackFacts).toHaveBeenCalledExactlyOnceWith("a");
    expect(shown()).toEqual({
      ...before,
      Album: "Dawn • 2001",
      Channels: "Stereo",
      Size: "5 MB",
      "Date added": "March 9, 2026",
      "Album artist": "Various",
    });
    expect(Object.keys(shown()).slice(0, Object.keys(before).length)).toEqual(Object.keys(before));
    // Before the facts, so what is added after them does not move it.
    expect(close.compareDocumentPosition(document.querySelector(".facts")!)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it("name the channels, and the album artist only when it says something new", async () => {
    for (const [channels, name] of [
      [1, "Mono"],
      [2, "Stereo"],
      [6, "6 channels"],
      [null, undefined],
    ] as const) {
      vi.mocked(library.trackFacts).mockResolvedValue(facts({ channels, albumArtist: "Ann, Bob" }));
      const { unmount } = show();
      await act(async () => {});
      expect(shown().Channels).toBe(name);
      expect(shown()).not.toHaveProperty("Album artist");
      expect(shown()).toHaveProperty("Size");
      unmount();
    }
  });

  it("show the large cover, also one that is newer than the row", async () => {
    const answer = deferred<TrackFacts>();
    vi.mocked(library.trackFacts).mockReturnValue(answer.promise);
    show({ ...row, cover: "c1" });
    const picture = () => document.querySelector(".cover img")?.getAttribute("src");
    expect(picture()).toBe("http://cover.localhost/c1");
    await act(async () => answer.resolve(facts({ track: { ...row, cover: "c2" } })));
    expect(picture()).toBe("http://cover.localhost/c2");
  });

  it("ignore the answer for a track that is no longer shown", async () => {
    const answers = new Map([
      ["a", deferred<TrackFacts>()],
      ["b", deferred<TrackFacts>()],
    ]);
    vi.mocked(library.trackFacts).mockImplementation((id) => answers.get(id)!.promise);
    const other = track("b", { title: "Evening" });
    const { rerender } = show();
    rerender(<TrackDetails track={other} onClose={() => {}} />);
    await act(async () => answers.get("b")!.resolve(facts({ track: other, sizeBytes: 1024 })));
    await act(async () => answers.get("a")!.resolve(facts()));
    expect(screen.getByRole("dialog")).toHaveTextContent("Evening");
    expect(shown().Size).toBe("1 kB");

    // The rest of the track before is gone while that of the next one is on its way.
    vi.mocked(library.trackFacts).mockReturnValue(new Promise(() => {}));
    rerender(<TrackDetails track={row} onClose={() => {}} />);
    expect(shown()).not.toHaveProperty("Size");
  });

  it("keep what the row knows when the rest cannot be read", async () => {
    vi.mocked(library.trackFacts).mockRejectedValue("listChanged");
    show();
    await act(async () => {});
    expect(shown()).toMatchObject({ Artists: "Ann, Bob", Album: "Dawn" });
    expect(shown()).not.toHaveProperty("Size");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(useNoticeStore.getState().notice).toBeNull();
  });
});
