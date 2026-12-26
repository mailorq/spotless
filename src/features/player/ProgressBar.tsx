// SPDX-License-Identifier: GPL-3.0-or-later
import { type CSSProperties, useState } from "react";
import { useT } from "../../i18n";
import { player } from "../../ipc/player";
import { usePositionStore } from "../../state/player";
import { formatTime } from "./time";

/** Reads only the position store, so position updates re-render nothing else. */
export function ProgressBar({ disabled }: { disabled: boolean }) {
  const { t } = useT();
  const positionMs = usePositionStore((position) => position.positionMs);
  const durationMs = usePositionStore((position) => position.durationMs);
  // While the user drags, the slider shows the dragged value; the seek is sent on release.
  const [dragged, setDragged] = useState<number | null>(null);
  const max = durationMs ?? 0;
  const shown = Math.min(dragged ?? positionMs, max);

  const commit = () => {
    if (dragged !== null) {
      player.seek(dragged).catch(() => {});
      setDragged(null);
    }
  };

  return (
    <div className="progress">
      <span className="progress__time" aria-hidden="true">
        {formatTime(shown)}
      </span>
      <input
        type="range"
        className="progress__slider"
        aria-label={t("player.position")}
        aria-valuetext={t("player.positionValue", {
          position: formatTime(shown),
          duration: formatTime(durationMs),
        })}
        min={0}
        max={max}
        step={1000}
        value={shown}
        style={{ "--fill": max === 0 ? 0 : shown / max } as CSSProperties}
        disabled={disabled || max === 0}
        onChange={(event) => setDragged(Number(event.currentTarget.value))}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
      <span className="progress__time" aria-hidden="true">
        {formatTime(durationMs)}
      </span>
    </div>
  );
}
