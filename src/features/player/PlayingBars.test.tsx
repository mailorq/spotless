// SPDX-License-Identifier: GPL-3.0-or-later
import { act, render } from "@testing-library/react";
import type { PlayerState } from "../../ipc/player";
import { usePlayerStore } from "../../state/player";
import { PlayingBars } from "./PlayingBars";

const state = (status: PlayerState["status"]): PlayerState => ({
  status,
  current: { entryId: 1, trackId: "a" },
  durationMs: 1,
  volume: 1,
  repeat: "off",
  shuffle: false,
  error: null,
});

it("moves while a track plays and stands while it is paused, out of sight of assistive technology", () => {
  usePlayerStore.setState({ state: state("playing") });
  const { container } = render(<PlayingBars />);
  const bars = container.firstElementChild!;
  expect(bars).toHaveAttribute("aria-hidden", "true");
  expect(bars).not.toHaveClass("bars--standing");
  act(() => usePlayerStore.setState({ state: state("paused") }));
  expect(bars).toHaveClass("bars--standing");
});
