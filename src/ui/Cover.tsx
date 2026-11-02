// SPDX-License-Identifier: GPL-3.0-or-later
import { Icon, type IconName } from "./Icon";

/** Number of placeholder tones defined in the stylesheet (`.cover--tone-N`). */
export const COVER_TONES = 8;

/** A stable tone for an id (FNV-1a), so an album and its tracks always share one. */
export function toneOf(seed: string): number {
  let hash = 0x811c9dc5;
  for (let index = 0; index < seed.length; index += 1) {
    hash ^= seed.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0) % COVER_TONES;
}

const segmenter = typeof Intl.Segmenter === "function" ? new Intl.Segmenter() : null;

/** The first character a reader sees, so a name that starts with a combined emoji or accent stays whole. */
export function initialOf(name: string, locale: string): string {
  const trimmed = name.trim();
  const first = segmenter ? segmenter.segment(trimmed)[Symbol.iterator]().next().value?.segment : Array.from(trimmed)[0];
  return first ? first.toLocaleUpperCase(locale) : "?";
}

export type CoverSize = "row" | "card" | "view";

interface CoverProps {
  seed: string;
  size: CoverSize;
  /** Artists are round and show their initial; everything else is square with a glyph. */
  round?: boolean;
  glyph?: IconName;
  letter?: string;
  /** The tile of the whole library rather than of one album or artist. */
  accent?: boolean;
}

/**
 * Covers are not stored yet, so every place that shows one draws a placeholder of the same
 * size from the id; the layout does not change when real covers arrive.
 */
export function Cover({ seed, size, round = false, glyph = "disc", letter, accent = false }: CoverProps) {
  const shape = round ? "cover--round" : "cover--square";
  const tone = accent ? "cover--accent" : `cover--tone-${toneOf(seed)}`;
  return (
    <span className={`cover cover--${size} ${shape} ${tone}`} aria-hidden="true">
      {letter !== undefined ? <span className="cover__letter">{letter}</span> : <Icon name={glyph} />}
    </span>
  );
}
