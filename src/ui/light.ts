// SPDX-License-Identifier: GPL-3.0-or-later
// The light a cover throws on the window: its hue and how strong it is. How light or dark the
// surfaces get is up to the theme (src/styles.css), so no picture can make a text unreadable.

export interface Light {
  /** Hue in OKLCH, in degrees. */
  hue: number;
  /** Chroma in OKLCH, from 0 for a grey picture up to `MAX_CHROMA`. */
  chroma: number;
}

export const MAX_CHROMA = 0.16;

/** The light of what has no picture, one of them for each id. The stylesheet has a placeholder in each (`.cover--tone-N`). */
export const TONES: readonly Light[] = [25, 55, 95, 145, 195, 250, 295, 345].map((hue) => ({ hue, chroma: 0.1 }));

/** Below this a colour is taken for grey: JPEG gives grey pictures traces of colour. */
const GREY = 0.025;
/** The part of a picture that has to have a colour before it gives any light, and before it gives all of it. */
const LEAST_SHARE = 0.01;
const FULL_SHARE = 0.12;
const BINS = 36;

function linear(channel: number): number {
  const value = channel / 255;
  return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
}

/** The lightness and the two colour axes of OKLab for an sRGB colour. */
function okLab(red: number, green: number, blue: number): { l: number; a: number; b: number } {
  const r = linear(red);
  const g = linear(green);
  const b = linear(blue);
  const long = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const medium = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const short = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return {
    l: 0.2104542553 * long + 0.793617785 * medium - 0.0040720468 * short,
    a: 1.9779984951 * long - 2.428592205 * medium + 0.4505937099 * short,
    b: 0.0259040371 * long + 0.7827717662 * medium - 0.808675766 * short,
  };
}

/** A stable tone for an id (FNV-1a), so an album and its tracks always share one. */
export function toneOf(seed: string): number {
  let hash = 0x811c9dc5;
  for (let index = 0; index < seed.length; index += 1) {
    hash ^= seed.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0) % TONES.length;
}

/** The id of the record that the window shows while there is no other: at the first start and in an empty library. */
export const OWN_RECORD = "spotless";

/** The light of a picture given as RGBA pixels: that of the hue with the most colour in it. */
export function lightOf(pixels: ArrayLike<number>): Light {
  const count = Math.floor(pixels.length / 4);
  const coloured: Array<{ a: number; b: number; chroma: number; bin: number }> = [];
  const mass = new Array<number>(BINS).fill(0);
  for (let at = 0; at < count * 4; at += 4) {
    const { l, a, b } = okLab(pixels[at]!, pixels[at + 1]!, pixels[at + 2]!);
    const chroma = Math.hypot(a, b);
    // The hue of a nearly black pixel is noise, and nobody sees it.
    if (chroma < GREY || l < 0.18) continue;
    const turn = (Math.atan2(b, a) / (2 * Math.PI) + 1) % 1;
    const bin = Math.floor(turn * BINS) % BINS;
    coloured.push({ a, b, chroma, bin });
    mass[bin]! += chroma;
  }
  // A hue on the edge of two bins counts in both.
  const around = mass.map((own, bin) => own + (mass[(bin + 1) % BINS]! + mass[(bin + BINS - 1) % BINS]!) / 2);
  const best = around.indexOf(Math.max(...around));
  const chosen = coloured.filter(({ bin }) => {
    const distance = Math.abs(bin - best);
    return Math.min(distance, BINS - distance) <= 1;
  });
  const share = count === 0 ? 0 : chosen.length / count;
  if (share < LEAST_SHARE) return { hue: 0, chroma: 0 };
  const sum = { a: 0, b: 0, chroma: 0, weight: 0 };
  for (const { a, b, chroma } of chosen) {
    sum.a += a;
    sum.b += b;
    sum.chroma += chroma * chroma;
    sum.weight += chroma;
  }
  const strength = Math.min(1, (share - LEAST_SHARE) / (FULL_SHARE - LEAST_SHARE));
  return {
    hue: ((Math.atan2(sum.b, sum.a) * 180) / Math.PI + 360) % 360,
    chroma: Math.min(MAX_CHROMA, sum.chroma / sum.weight) * strength,
  };
}
