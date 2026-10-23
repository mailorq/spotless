// SPDX-License-Identifier: GPL-3.0-or-later
// The only module that talks to the Rust side. Shapes match src-tauri/src/ipc.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Status = "stopped" | "playing" | "paused";
export type Repeat = "off" | "one" | "all";
export type PlayerError = "fileMissing" | "unsupportedFormat" | "decodeFailed" | "deviceUnavailable";
export type CommandError =
  | "invalidInput"
  | "playerUnavailable"
  | "libraryUnavailable"
  | "libraryLocked"
  | "libraryTooNew"
  | "storageFailed";

export interface Entry {
  entryId: number;
  trackId: string;
}

export interface PlayerState {
  status: Status;
  current: Entry | null;
  durationMs: number | null;
  volume: number;
  repeat: Repeat;
  shuffle: boolean;
  error: PlayerError | null;
}

export interface Queue {
  current: Entry | null;
  upcoming: Entry[];
  upcomingTotal: number;
}

export interface Position {
  positionMs: number;
  durationMs: number | null;
}

export interface Snapshot {
  state: PlayerState | null;
  queue: Queue | null;
  position: Position | null;
}

export interface TrackSummary {
  id: string;
  title: string;
  artists: string[];
  album: string | null;
  durationMs: number | null;
  container: string;
  codec: string;
  bitrateKbps: number | null;
  sampleRateHz: number | null;
  lossless: boolean;
}

const COMMAND_ERRORS: readonly CommandError[] = [
  "invalidInput",
  "playerUnavailable",
  "libraryUnavailable",
  "libraryLocked",
  "libraryTooNew",
  "storageFailed",
];

/** Rejections carry a stable code; anything else from the Rust side is reported as unavailable. */
export function commandError(reason: unknown): CommandError {
  return COMMAND_ERRORS.find((code) => code === reason) ?? "playerUnavailable";
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (reason) {
    throw commandError(reason);
  }
}

export const player = {
  snapshot: () => call<Snapshot>("player_snapshot"),
  playTracks: (trackIds: string[], start: number) => call<void>("player_play_tracks", { trackIds, start }),
  pause: () => call<void>("player_pause"),
  resume: () => call<void>("player_resume"),
  toggle: () => call<void>("player_toggle"),
  stop: () => call<void>("player_stop"),
  next: () => call<void>("player_next"),
  previous: () => call<void>("player_previous"),
  seek: (positionMs: number) => call<void>("player_seek", { positionMs: Math.max(0, Math.round(positionMs)) }),
  setVolume: (level: number) => call<void>("player_set_volume", { level: Math.min(1, Math.max(0, level)) }),
  setRepeat: (repeat: Repeat) => call<void>("player_set_repeat", { repeat }),
  setShuffle: (on: boolean) => call<void>("player_set_shuffle", { on }),
  enqueue: (trackIds: string[]) => call<void>("player_enqueue", { trackIds }),
  playNext: (trackIds: string[]) => call<void>("player_play_next", { trackIds }),
  remove: (entryId: number) => call<void>("player_remove", { entryId }),
  move: (entryId: number, to: number) => call<void>("player_move", { entryId, to }),
  clear: () => call<void>("player_clear"),
};

export const library = {
  tracks: (limit: number, offset: number) => call<TrackSummary[]>("library_tracks", { limit, offset }),
};

export interface PlayerListeners {
  onState: (state: PlayerState) => void;
  onQueue: (queue: Queue) => void;
  onPosition: (position: Position) => void;
}

/**
 * Subscribes to player events; the returned function removes every listener. When one
 * subscription fails, the ones that succeeded are removed before the failure is thrown.
 */
export async function listenToPlayer(listeners: PlayerListeners): Promise<UnlistenFn> {
  const results = await Promise.allSettled([
    listen<PlayerState>("player://state", (event) => listeners.onState(event.payload)),
    listen<Queue>("player://queue", (event) => listeners.onQueue(event.payload)),
    listen<Position>("player://position", (event) => listeners.onPosition(event.payload)),
  ]);
  const unlisten = results.flatMap((result) => (result.status === "fulfilled" ? [result.value] : []));
  const failure = results.find((result) => result.status === "rejected");
  if (failure) {
    unlisten.forEach((stop) => stop());
    throw failure.reason;
  }
  return () => unlisten.forEach((stop) => stop());
}
