// SPDX-License-Identifier: GPL-3.0-or-later
import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { act, fireEvent, render } from "@testing-library/react";
import { libraryChanged } from "../state/changes";
import { Cover, initialOf } from "./Cover";
import { toneOf, TONES } from "./light";

describe("Cover", () => {
  it("gives an id the same tone every time and spreads ids over all tones", () => {
    expect(toneOf("al-1")).toBe(toneOf("al-1"));
    const tones = new Set(Array.from({ length: 200 }, (_, index) => toneOf(`album-${index}`)));
    expect(tones.size).toBe(TONES.length);
    for (const tone of tones) {
      expect(tone).toBeGreaterThanOrEqual(0);
      expect(tone).toBeLessThan(TONES.length);
    }
  });

  it("takes the first character a reader sees as the initial", () => {
    expect(initialOf("  élan", "en")).toBe("É");
    expect(initialOf("école", "en")).toBe("É");
    expect(initialOf("👩‍🎤 Singer", "en")).toBe("👩‍🎤");
    expect(initialOf("   ", "en")).toBe("?");
  });

  it("is a placeholder of a fixed size that assistive technology skips", () => {
    const { container } = render(<Cover seed="al-1" size="row" />);
    const cover = container.firstElementChild!;
    expect(cover).toHaveAttribute("aria-hidden", "true");
    expect(cover).toHaveClass("cover", "cover--row", "cover--square", `cover--tone-${toneOf("al-1")}`);
    const { container: round } = render(<Cover seed="ar-1" size="card" round letter="A" />);
    expect(round.firstElementChild).toHaveClass("cover--round");
    expect(round.textContent).toBe("A");
  });

  describe("with a picture", () => {
    beforeEach(() => mockConvertFileSrc("windows"));

    const pictureIn = (container: HTMLElement) => container.querySelector("img");

    it("lies over the placeholder, is loaded when it is needed and cannot be dragged by itself", () => {
      const { container } = render(<Cover seed="al-1" size="card" cover="c1" glyph="playlist" />);
      const picture = pictureIn(container);
      expect(picture).toHaveAttribute("alt", "");
      expect(picture).toHaveAttribute("loading", "lazy");
      expect(picture).toHaveAttribute("decoding", "async");
      expect(picture).toHaveAttribute("draggable", "false");
      expect(container.firstElementChild).toHaveClass("cover--card", `cover--tone-${toneOf("al-1")}`);
      expect(container.querySelector("svg")).toBeInTheDocument();
    });

    it("is the small one in rows and cards and the large one on a tile and in a header", () => {
      const { container, rerender } = render(<Cover seed="al-1" size="row" cover="c1" />);
      expect(pictureIn(container)).toHaveAttribute("src", "http://cover.localhost/c1-small");
      rerender(<Cover seed="al-1" size="card" cover="c1" />);
      expect(pictureIn(container)).toHaveAttribute("src", "http://cover.localhost/c1-small");
      rerender(<Cover seed="al-1" size="tile" cover="c1" />);
      expect(pictureIn(container)).toHaveAttribute("src", "http://cover.localhost/c1");
      expect(pictureIn(container)).toHaveAttribute("loading", "lazy");
      rerender(<Cover seed="al-1" size="view" cover="c1" />);
      expect(pictureIn(container)).toHaveAttribute("loading", "eager");
      expect(pictureIn(container)).toHaveAttribute("decoding", "sync");
      expect(pictureIn(container)).toHaveAttribute("src", "http://cover.localhost/c1");
    });

    it("gives way to the placeholder when it cannot be read, until another one takes its place", () => {
      const { container, rerender } = render(<Cover seed="al-1" size="row" cover="gone" />);
      fireEvent.error(pictureIn(container)!);
      expect(pictureIn(container)).toBeNull();
      expect(container.querySelector(".cover__record")).toBeInTheDocument();
      rerender(<Cover seed="al-1" size="row" cover="gone" />);
      expect(pictureIn(container)).toBeNull();
      rerender(<Cover seed="al-2" size="row" cover="c2" />);
      expect(pictureIn(container)).toHaveAttribute("src", "http://cover.localhost/c2-small");
      rerender(<Cover seed="al-3" size="row" cover={null} />);
      expect(pictureIn(container)).toBeNull();
    });

    it("is tried again after a change of the library when it failed, and else left alone", () => {
      const { container } = render(<Cover seed="al-1" size="row" cover="c1" />);
      const first = pictureIn(container)!;
      act(libraryChanged);
      expect(pictureIn(container)).toBe(first);
      fireEvent.error(first);
      expect(pictureIn(container)).toBeNull();
      act(libraryChanged);
      expect(pictureIn(container)).toHaveAttribute("src", "http://cover.localhost/c1-small");
      fireEvent.error(pictureIn(container)!);
      expect(pictureIn(container)).toBeNull();
    });
  });
});
