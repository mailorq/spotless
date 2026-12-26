// SPDX-License-Identifier: GPL-3.0-or-later
import { act, renderHook } from "@testing-library/react";
import { useTrackList, type View } from "../state/browse";
import { useAlbums, useLibraryStore } from "../state/library";
import { usePlayerStore } from "../state/player";
import { album, artist, track } from "../test-fixtures";
import { type Light, OWN_RECORD, toneOf, TONES } from "../ui/light";
import { lightStyle, useNowLight, useViewLight } from "./windowLight";

vi.mock("../ipc/library", () => ({ MAX_PAGE: 500, library: {} }));

const QUIET: Light = { hue: 0, chroma: 0 };
const toneFor = (id: string) => TONES[toneOf(id)]!;
const light = (view: View) => renderHook(() => useViewLight(view)).result.current;

function play(id: string | null, albumId: string | null = null) {
  act(() => {
    if (id !== null) useLibraryStore.getState().remember([track(id, { albumId })]);
    usePlayerStore.setState({
      state:
        id === null
          ? null
          : {
              status: "playing",
              current: { entryId: 1, trackId: id },
              durationMs: 1,
              volume: 1,
              repeat: "off",
              shuffle: false,
              error: null,
            },
    });
  });
}

beforeEach(() => {
  play(null);
  useAlbums.setState({ items: [], complete: true, error: null });
  useTrackList.setState({ items: [], complete: false });
});

describe("the light of the window", () => {
  it("is that of what plays, and none before anything does", () => {
    expect(renderHook(() => useNowLight()).result.current).toEqual(QUIET);
    play("a", "al7");
    expect(renderHook(() => useNowLight()).result.current).toEqual(toneFor("al7"));
    play("b");
    expect(renderHook(() => useNowLight()).result.current).toEqual(toneFor("b"));
  });

  it("falls on an album and an artist from their own cover, whatever plays", () => {
    play("a", "al7");
    expect(light({ kind: "album", album: album("al2") })).toEqual(toneFor("al2"));
    expect(light({ kind: "artist", artist: artist("ar3") })).toEqual(toneFor("ar3"));
  });

  it("falls on the wall and on all tracks from what plays, else from the first cover in them", () => {
    expect(light({ kind: "albums" })).toEqual(QUIET);
    expect(light({ kind: "all" })).toEqual(QUIET);
    act(() => useTrackList.setState({ complete: true }));
    expect(light({ kind: "all" })).toEqual(toneFor(OWN_RECORD));
    act(() => {
      useAlbums.setState({ items: [album("al5"), album("al6")] });
      useTrackList.setState({ items: [{ id: "x", track: track("x", { albumId: "al8" }), item: null }] });
    });
    expect(light({ kind: "albums" })).toEqual(toneFor("al5"));
    expect(light({ kind: "all" })).toEqual(toneFor("al8"));
    play("a", "al7");
    expect(light({ kind: "albums" })).toEqual(toneFor("al7"));
    expect(light({ kind: "all" })).toEqual(toneFor("al7"));
  });

  it("is handed to the stylesheet as a hue and a chroma", () => {
    expect(lightStyle("view", { hue: 41.26, chroma: 0.12345 })).toEqual({ "--view-hue": "41.3", "--view-chroma": "0.123" });
  });
});
