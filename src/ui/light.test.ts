// SPDX-License-Identifier: GPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { lightOf, MAX_CHROMA } from "./light";

type Colour = [number, number, number];

/** A picture of 1024 pixels with the given parts of each colour. */
function picture(...parts: Array<[Colour, number]>): Uint8ClampedArray {
  const pixels = new Uint8ClampedArray(1024 * 4);
  let at = 0;
  for (const [colour, part] of parts) {
    for (let left = Math.round(part * 1024); left > 0 && at < pixels.length; left -= 1, at += 4) {
      pixels.set([...colour, 255], at);
    }
  }
  return pixels;
}

const GREY: Colour = [140, 140, 136];
const RED: Colour = [200, 40, 40];
const GREEN: Colour = [40, 150, 60];

describe("lightOf", () => {
  it.each<[string, Colour, number]>([
    ["red", RED, 27],
    ["green", GREEN, 147],
    ["blue", [40, 70, 200], 267],
    ["yellow", [245, 196, 0], 90],
  ])("finds the hue of a %s picture", (_, colour, hue) => {
    const light = lightOf(picture([colour, 1]));
    expect(Math.abs(light.hue - hue)).toBeLessThan(6);
    expect(light.chroma).toBeGreaterThan(0.1);
  });

  it.each<[string, Colour]>([
    ["white", [255, 255, 255]],
    ["black", [0, 0, 0]],
    ["grey", GREY],
    ["nearly black, with a trace of blue", [4, 4, 14]],
  ])("gives no colour to a %s picture", (_, colour) => {
    expect(lightOf(picture([colour, 1]))).toEqual({ hue: 0, chroma: 0 });
  });

  it("takes the colour of a small part over a grey rest", () => {
    const light = lightOf(picture([GREY, 0.75], [[224, 90, 43], 0.25]));
    expect(Math.abs(light.hue - 41)).toBeLessThan(6);
    expect(light.chroma).toBeGreaterThan(0.1);
  });

  it("takes one of two colours instead of the brown between them", () => {
    const light = lightOf(picture([RED, 0.6], [GREEN, 0.4]));
    expect(Math.abs(light.hue - 27)).toBeLessThan(6);
  });

  it("joins the hues on both sides of zero", () => {
    const light = lightOf(picture([[214, 50, 110], 0.5], [[214, 50, 84], 0.5]));
    expect(Math.min(light.hue, 360 - light.hue)).toBeLessThan(15);
    expect(light.chroma).toBeGreaterThan(0.1);
  });

  it("gives less light for a few coloured pixels, and none for a speck", () => {
    const some = lightOf(picture([GREY, 0.95], [RED, 0.05])).chroma;
    expect(some).toBeGreaterThan(0);
    expect(some).toBeLessThan(lightOf(picture([GREY, 0.5], [RED, 0.5])).chroma / 2);
    expect(lightOf(picture([GREY, 0.995], [RED, 0.005])).chroma).toBe(0);
  });

  it("stays in its limits for every colour, and for no picture at all", () => {
    for (let red = 0; red <= 255; red += 51) {
      for (let green = 0; green <= 255; green += 51) {
        for (let blue = 0; blue <= 255; blue += 51) {
          const light = lightOf(picture([[red, green, blue], 1]));
          expect(light.chroma).toBeGreaterThanOrEqual(0);
          expect(light.chroma).toBeLessThanOrEqual(MAX_CHROMA);
          expect(light.hue).toBeGreaterThanOrEqual(0);
          expect(light.hue).toBeLessThan(360);
        }
      }
    }
    expect(lightOf([])).toEqual({ hue: 0, chroma: 0 });
  });
});
