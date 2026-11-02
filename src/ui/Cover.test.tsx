// SPDX-License-Identifier: GPL-3.0-or-later
import { render } from "@testing-library/react";
import { Cover, COVER_TONES, initialOf, toneOf } from "./Cover";

describe("Cover", () => {
  it("gives an id the same tone every time and spreads ids over all tones", () => {
    expect(toneOf("al-1")).toBe(toneOf("al-1"));
    const tones = new Set(Array.from({ length: 200 }, (_, index) => toneOf(`album-${index}`)));
    expect(tones.size).toBe(COVER_TONES);
    for (const tone of tones) {
      expect(tone).toBeGreaterThanOrEqual(0);
      expect(tone).toBeLessThan(COVER_TONES);
    }
  });

  it("takes the first character a reader sees as the initial", () => {
    expect(initialOf("  élan", "en")).toBe("É");
    expect(initialOf("щедрин", "ru")).toBe("Щ");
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
});
