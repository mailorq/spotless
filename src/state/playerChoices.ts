// SPDX-License-Identifier: GPL-3.0-or-later
// Volume, repeat and shuffle, kept across starts. The queue is kept by the application itself.
import { player, type PlayerState, type Repeat } from "../ipc/player";

const STORAGE_KEY = "spotless.player";
const REPEATS: readonly unknown[] = ["off", "one", "all"] satisfies Repeat[];

export type PlayerChoices = Pick<PlayerState, "volume" | "repeat" | "shuffle">;

function isChoices(value: unknown): value is PlayerChoices {
  if (typeof value !== "object" || value === null) return false;
  const { volume, repeat, shuffle } = value as Record<string, unknown>;
  return (
    typeof volume === "number" && volume >= 0 && volume <= 1 && REPEATS.includes(repeat) && typeof shuffle === "boolean"
  );
}

export function storedChoices(): PlayerChoices | null {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null");
    return isChoices(value) ? { volume: value.volume, repeat: value.repeat, shuffle: value.shuffle } : null;
  } catch {
    return null;
  }
}

export function rememberChoices({ volume, repeat, shuffle }: PlayerChoices) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ volume, repeat, shuffle }));
  } catch {
    // The choices still apply until the application closes.
  }
}

/** Sends what differs from `current` to the engine, which answers with its new state. */
export async function restoreChoices(stored: PlayerChoices, current: PlayerChoices) {
  const changes: Array<Promise<void>> = [];
  if (stored.volume !== current.volume) changes.push(player.setVolume(stored.volume));
  if (stored.repeat !== current.repeat) changes.push(player.setRepeat(stored.repeat));
  if (stored.shuffle !== current.shuffle) changes.push(player.setShuffle(stored.shuffle));
  await Promise.allSettled(changes);
}
