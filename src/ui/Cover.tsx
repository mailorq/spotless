// SPDX-License-Identifier: GPL-3.0-or-later
import { useState, useSyncExternalStore } from "react";
import { coverAddress } from "../ipc/covers";
import { followLibrary, libraryVersion } from "../state/changes";
import { Icon, type IconName } from "./Icon";
import { toneOf } from "./light";

const segmenter = typeof Intl.Segmenter === "function" ? new Intl.Segmenter() : null;

/** The first character a reader sees, so a name that starts with a combined emoji or accent stays whole. */
export function initialOf(name: string, locale: string): string {
  const trimmed = name.trim();
  const first = segmenter ? segmenter.segment(trimmed)[Symbol.iterator]().next().value?.segment : Array.from(trimmed)[0];
  return first ? first.toLocaleUpperCase(locale) : "?";
}

export type CoverSize = "row" | "card" | "tile" | "view";

interface CoverProps {
  /** Decides the tone of the placeholder. */
  seed: string;
  size: CoverSize;
  /** The picture to show, if there is one. */
  cover?: string | null;
  /** Artists are round and show their initial; everything else is square with a glyph. */
  round?: boolean;
  glyph?: IconName;
  letter?: string;
  /** The tile of the whole library rather than of one album or artist. */
  accent?: boolean;
}

/** Changes when something in the library did, so what could not be read is worth another try. */
export function useLibraryVersion(): number {
  return useSyncExternalStore(followLibrary, libraryVersion);
}

/**
 * Lies over the placeholder, which stays in sight until the picture is there and when it cannot be
 * read. An import can make a missing file again under the same address, so each change of the
 * library gives a picture that failed another try. The one cover of a view is painted together with
 * the view, so that it does not blink when it comes from another place of the window.
 */
function Picture({ address, atOnce }: { address: string; atOnce: boolean }) {
  const version = useLibraryVersion();
  const [failedAt, setFailedAt] = useState<number | null>(null);
  if (failedAt === version) return null;
  return (
    <img
      className="cover__picture"
      loading={atOnce ? "eager" : "lazy"}
      decoding={atOnce ? "sync" : "async"}
      src={address}
      alt=""
      draggable={false}
      onError={() => setFailedAt(version)}
    />
  );
}

/** A placeholder drawn from the id, with the picture over it when there is one. */
export function Cover({ seed, size, cover, round = false, glyph = "disc", letter, accent = false }: CoverProps) {
  const shape = round ? "cover--round" : "cover--square";
  const tone = accent ? "cover--accent" : `cover--tone-${toneOf(seed)}`;
  const record = letter === undefined && glyph === "disc" && !accent;
  const address = cover ? coverAddress(cover, size === "view" || size === "tile" ? "large" : "small") : null;
  return (
    <span className={`cover cover--${size} ${shape} ${tone}`} aria-hidden="true">
      {letter !== undefined && <span className="cover__letter">{letter}</span>}
      {letter === undefined && (record ? <span className="cover__record" /> : <Icon name={glyph} />)}
      {/* The key starts another picture afresh, without the failure of the one before it. */}
      {address !== null && <Picture key={address} address={address} atOnce={size === "view"} />}
    </span>
  );
}
