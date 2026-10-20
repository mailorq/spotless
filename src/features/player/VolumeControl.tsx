// SPDX-License-Identifier: GPL-3.0-or-later
import { useState } from "react";
import { useT } from "../../i18n";
import { player } from "../../ipc/player";
import { usePlayerStore } from "../../state/player";
import { Icon } from "../../ui/Icon";

export function VolumeControl() {
  const { t, tn } = useT();
  const volume = usePlayerStore((store) => store.state?.volume ?? null);
  // Shown while the engine has not confirmed the new level yet, so the slider does not jump.
  const [pending, setPending] = useState<number | null>(null);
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
          player.setVolume(level).catch(() => {});
        }}
        onPointerUp={() => setPending(null)}
        onBlur={() => setPending(null)}
      />
    </label>
  );
}
