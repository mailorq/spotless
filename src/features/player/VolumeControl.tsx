// SPDX-License-Identifier: GPL-3.0-or-later
import { type CSSProperties, useEffect, useRef, useState } from "react";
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
      lastSent.current = performance.now();
      player.setVolume(latest.current).catch(() => {});
    };
    const wait = lastSent.current + VOLUME_SEND_INTERVAL_MS - performance.now();
    if (wait <= 0) {
      flush();
    } else if (timer.current === null) {
      timer.current = setTimeout(flush, wait);
    }
  };
}

/** On narrow windows (`compact`) the slider opens from a button above the player bar. */
export function VolumeControl({ compact = false }: { compact?: boolean }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    return () => document.removeEventListener("pointerdown", onPointerDown, true);
  }, [open]);

  if (!compact) {
    return <VolumeSlider />;
  }
  return (
    <div
      ref={root}
      className="volume-popup"
      onKeyDown={(event) => {
        if (open && event.key === "Escape") {
          event.preventDefault();
          setOpen(false);
          root.current?.querySelector<HTMLElement>("button")?.focus();
        }
      }}
    >
      <button
        type="button"
        className="icon-button"
        aria-label={t("player.volume")}
        title={t("player.volume")}
        aria-expanded={open}
        aria-controls="volume-popup"
        onClick={() => setOpen((value) => !value)}
      >
        <Icon name="volume" />
      </button>
      {open && (
        <div id="volume-popup" className="volume-popup__panel">
          <VolumeSlider autoFocus />
        </div>
      )}
    </div>
  );
}

function VolumeSlider({ autoFocus = false }: { autoFocus?: boolean }) {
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
        autoFocus={autoFocus}
        type="range"
        min={0}
        max={100}
        step={1}
        value={percent}
        style={{ "--fill": percent / 100 } as CSSProperties}
        disabled={volume === null}
        aria-valuetext={tn("player.volumeValue", percent)}
        onChange={(event) => {
          const level = Number(event.currentTarget.value) / 100;
          setPending(level);
          sendVolume(level);
        }}
        onBlur={() => setPending(null)}
      />
    </label>
  );
}
