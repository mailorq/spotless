// SPDX-License-Identifier: GPL-3.0-or-later
// Player commands and events. Shapes match crates/app/src/view.rs.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listenAll } from "./events";
import { call } from "./invoke";
import type { Group } from "./library";

/** The longest queue the engine takes (`MAX_QUEUE_LEN` in crates/audio). */
export const MAX_QUEUE = 100_000;

export type Status = "stopped" | "playing" | "paused";
export type Repeat = "off" | "one" | "all";
export type PlayerError = "fileMissing" | "unsupportedFormat" | "decodeFailed" | "deviceUnavailable";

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

/** A list the backend can play as a whole, whatever part of it the window has loaded. */
export type ListSource =
  | { kind: "all" }
  | { kind: "album"; id: string }
  | { kind: "artist"; id: string }
  | { kind: "playlist"; id: string }
  | { kind: "search"; query: string }
  | { kind: Group };

/** Where to start: the index the window shows and the track it shows there. */
export interface ListStart {
  position: number;
  trackId: string;
}

export const player = {
  snapshot: () => call<Snapshot>("player_snapshot"),
  playTracks: (trackIds: string[], start: number) => call<void>("player_play_tracks", { trackIds, start }),
  /**
   * Plays a whole list, from its first track for null. When the list changed, the copy of the
   * track nearest to the position is played; `listChanged` says that there is none left.
   */
  playList: (source: ListSource, from: ListStart | null) => call<void>("player_play_list", { source, from }),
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

export interface PlayerListeners {
  onState: (state: PlayerState) => void;
  onQueue: (queue: Queue) => void;
  onPosition: (position: Position) => void;
}

/** Subscribes to player events; the returned function removes every listener. */
export function listenToPlayer(listeners: PlayerListeners): Promise<UnlistenFn> {
  return listenAll({
    "player://state": (state: PlayerState) => listeners.onState(state),
    "player://queue": (queue: Queue) => listeners.onQueue(queue),
    "player://position": (position: Position) => listeners.onPosition(position),
  });
}
