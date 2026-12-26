// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, renderHook, waitFor } from "@testing-library/react";
import { libraryChanged } from "../state/changes";
import { TONES } from "./light";
import { useLight } from "./useLight";

const TONE = TONES[0]!;
const RED = [200, 40, 40, 255];
const BLUE = [40, 70, 200, 255];

/** What each address shows; null for one that cannot be read. */
let pictures: Record<string, number[] | null>;
let asked: Array<{ address: string; crossOrigin: string | null }>;
let shown: number[];

beforeEach(() => {
  mockConvertFileSrc("windows");
  pictures = {};
  asked = [];
  vi.stubGlobal(
    "Image",
    class {
      crossOrigin: string | null = null;
      src = "";
      decode() {
        asked.push({ address: this.src, crossOrigin: this.crossOrigin });
        const pixel = pictures[this.src];
        if (!pixel) return Promise.reject(new Error("no picture"));
        shown = pixel;
        return Promise.resolve();
      }
    },
  );
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    drawImage: () => {},
    getImageData: () => ({ data: Array.from({ length: 32 * 32 }, () => shown).flat() }),
  } as unknown as CanvasRenderingContext2D & GPUCanvasContext);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const address = (cover: string) => `http://cover.localhost/${cover}-small?light`;

function followed(cover: string | null) {
  return renderHook(({ cover }: { cover: string | null }) => useLight(cover, TONE), { initialProps: { cover } });
}

describe("useLight", () => {
  it("is the light without a picture when there is none", () => {
    expect(followed(null).result.current).toBe(TONE);
    expect(asked).toEqual([]);
  });

  it("reads the small picture once, in the way that lets the page see its pixels", async () => {
    pictures[address("a1")] = RED;
    const first = followed("a1");
    expect(first.result.current).toBe(TONE);
    await waitFor(() => expect(first.result.current.hue).toBeCloseTo(26.6, 0));
    expect(followed("a1").result.current).toBe(first.result.current);
    expect(asked).toEqual([{ address: address("a1"), crossOrigin: "anonymous" }]);
  });

  it("keeps the last light until the next one is known", async () => {
    pictures[address("b1")] = RED;
    pictures[address("b2")] = BLUE;
    const { result, rerender } = followed("b1");
    await waitFor(() => expect(result.current).not.toBe(TONE));
    const red = result.current;
    rerender({ cover: "b2" });
    expect(result.current).toBe(red);
    await waitFor(() => expect(result.current.hue).toBeGreaterThan(250));
    rerender({ cover: null });
    expect(result.current).toBe(TONE);
  });

  it("does not go back to a light from before a view without a cover", async () => {
    pictures[address("d1")] = RED;
    pictures[address("d2")] = BLUE;
    const { result, rerender } = followed("d1");
    await waitFor(() => expect(result.current).not.toBe(TONE));
    rerender({ cover: null });
    rerender({ cover: "d2" });
    expect(result.current).toBe(TONE);
    await waitFor(() => expect(result.current.hue).toBeGreaterThan(250));
  });

  it("falls back when the picture cannot be read, and tries again after a change of the library", async () => {
    pictures[address("c1")] = RED;
    const { result, rerender } = followed("c1");
    await waitFor(() => expect(result.current).not.toBe(TONE));
    rerender({ cover: "c2" });
    await waitFor(() => expect(result.current).toBe(TONE));
    pictures[address("c2")] = BLUE;
    act(libraryChanged);
    await waitFor(() => expect(result.current.hue).toBeGreaterThan(250));
  });
});
