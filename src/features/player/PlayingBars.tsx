// SPDX-License-Identifier: GPL-3.0-or-later
import type { CSSProperties } from "react";
import { usePositionStore } from "../../state/player";

/** How long each bar takes from low to high and back, in milliseconds. */
const PERIODS = [1700, 1240, 1480];
const LOWEST = 0.25;

/**
 * Marks the track in the player. The bars move with the position of the track, so they stand while
 * it is paused, and are drawn in the same frames as the progress.
 */
export function PlayingBars() {
  const positionMs = usePositionStore((position) => position.positionMs);
  return (
    <span className="bars" aria-hidden="true">
      {PERIODS.map((period, bar) => {
        const wave = (1 - Math.cos((2 * Math.PI * positionMs) / period + bar + 1)) / 2;
        const level = (LOWEST + (1 - LOWEST) * wave).toFixed(2);
        return <span key={period} style={{ "--level": level } as CSSProperties} />;
      })}
    </span>
  );
}
