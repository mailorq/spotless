// SPDX-License-Identifier: GPL-3.0-or-later
import { act, render } from "@testing-library/react";
import { usePositionStore } from "../../state/player";
import { PlayingBars } from "./PlayingBars";

it("moves with the position of the track, out of sight of assistive technology", () => {
  usePositionStore.setState({ positionMs: 0, durationMs: 60_000 });
  const { container } = render(<PlayingBars />);
  const bars = container.firstElementChild!;
  expect(bars).toHaveAttribute("aria-hidden", "true");
  const levels = () => [...bars.children].map((bar) => (bar as HTMLElement).style.getPropertyValue("--level"));

  const seen = [levels()];
  for (let positionMs = 200; positionMs < 60_000; positionMs += 200) {
    act(() => usePositionStore.setState({ positionMs }));
    expect(levels()).not.toEqual(seen.at(-1));
    seen.push(levels());
  }
  const heights = seen.flat().map(Number);
  expect(Math.min(...heights)).toBeGreaterThanOrEqual(0.25);
  expect(Math.max(...heights)).toBeLessThanOrEqual(1);
});
