// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import { player } from "../../ipc/player";
import { usePlayerStore } from "../../state/player";
import { Icon } from "../../ui/Icon";

/** Dragging sends at most one volume change per interval; the last value is always sent. */
export const VOLUME_SEND_INTERVAL_MS = 50;

function useThrottledVolume() {
  const lastSent = useRef(Number.NEGATIVE_INFINITY);
  const latest = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current !== null) {
        clearTimeout(timer.current);
      }
    },
    [],
  );
  return (level: number) => {
    latest.current = level;
    const flush = () => {
      timer.current = null;
      lastSent.current = Date.now();
      player.setVolume(latest.current).catch(() => {});
    };
    const wait = lastSent.current + VOLUME_SEND_INTERVAL_MS - Date.now();
    if (wait <= 0) {
      flush();
    } else if (timer.current === null) {
      timer.current = setTimeout(flush, wait);
    }
  };
}

export function VolumeControl() {
  const { t, tn } = useT();
  const volume = usePlayerStore((store) => store.state?.volume ?? null);
  // Shown while the engine has not confirmed the new level yet, so the slider does not jump.
  const [pending, setPending] = useState<number | null>(null);
  const sendVolume = useThrottledVolume();
  const percent = Math.round((pending ?? volume ?? 0) * 100);

  return (
    <label className="volume">
      <Icon name="volume" />
      <span className="visually-hidden">{t("player.volume")}</span>
      <input
        type="range"
        min={0}
        max={100}
        step={1}
        value={percent}
        disabled={volume === null}
        aria-valuetext={tn("player.volumeValue", percent)}
        onChange={(event) => {
          const level = Number(event.currentTarget.value) / 100;
          setPending(level);
          sendVolume(level);
        }}
        onPointerUp={() => setPending(null)}
        onBlur={() => setPending(null)}
      />
    </label>
  );
}
