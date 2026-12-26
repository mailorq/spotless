// SPDX-License-Identifier: GPL-3.0-or-later
import type { CSSProperties } from "react";
import type { View } from "../state/browse";
import { useTrackList } from "../state/browse";
import { useLibraryStore } from "../state/library";
import { usePlayerStore } from "../state/player";
import { type Light, toneOf, TONES } from "../ui/light";
import { useLight } from "../ui/useLight";

/** What has no colour to give: the window before anything plays. */
const QUIET: Light = { hue: 0, chroma: 0 };

/** Hands a light to the stylesheet, which makes the colours of the theme from it. */
export function lightStyle(kind: "view" | "now", { hue, chroma }: Light): CSSProperties {
  return { [`--${kind}-hue`]: hue.toFixed(1), [`--${kind}-chroma`]: chroma.toFixed(3) } as CSSProperties;
}

function useCurrentTrack() {
  const current = usePlayerStore((store) => store.state?.current?.trackId ?? null);
  const track = useLibraryStore((store) => (current === null ? undefined : store.byId.get(current)));
  return { id: current, track };
}

/** The light of the track that plays, or has been playing until it was paused. */
export function useNowLight(): Light {
  const { id, track } = useCurrentTrack();
  return useLight(track?.cover, id === null ? QUIET : TONES[toneOf(track?.albumId ?? id)]!);
}

/**
 * The light of the open view: that of its cover, or of the tone its placeholder has. A list that
 * stands for no record of its own is lit by the track that plays, else by its first one.
 */
export function useViewLight(view: View): Light {
  const first = useTrackList((store) => store.items[0]?.track);
  const { id, track } = useCurrentTrack();
  let cover: string | null | undefined;
  let seed: string | null;
  switch (view.kind) {
    case "album":
      cover = first === undefined ? view.album.cover : first.cover;
      seed = view.album.id;
      break;
    case "playlist":
      cover = view.playlist.cover;
      seed = view.playlist.id;
      break;
    case "artist":
      cover = first?.cover;
      seed = view.artist.id;
      break;
    default: {
      const lamp = id === null ? first : track;
      cover = lamp?.cover;
      seed = lamp ? (lamp.albumId ?? lamp.id) : null;
    }
  }
  return useLight(cover, seed === null ? QUIET : TONES[toneOf(seed)]!);
}
