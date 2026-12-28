// SPDX-License-Identifier: GPL-3.0-or-later
import { usePlayerStore } from "../../state/player";

/** Marks the track in the player: the bars move while it plays and stand while it is paused. */
export function PlayingBars() {
  const playing = usePlayerStore((store) => store.state?.status === "playing");
  return (
    <span className={playing ? "bars" : "bars bars--standing"} aria-hidden="true">
      <span />
      <span />
      <span />
    </span>
  );
}
