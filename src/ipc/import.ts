// SPDX-License-Identifier: GPL-3.0-or-later
// Folder import commands and events. Shapes match crates/app/src/view.rs. The webview never
// sees or sends a path: a chosen folder is referred to by the id the Rust side hands out.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listenAll } from "./events";
import { call, type CommandError } from "./invoke";
import type { PlaylistCard } from "./playlists";

export interface FolderChoice {
  id: number;
  name: string;
}

export const CONTAINERS = ["mp3", "flac", "ogg", "wav", "mp4", "matroska"] as const;
export type Container = (typeof CONTAINERS)[number];

export interface FormatCount {
  container: Container;
  files: number;
}

export interface ScanPreview {
  audioFiles: number;
  audioBytes: number;
  formats: FormatCount[];
  notAudio: number;
  links: number;
  tooLarge: number;
  notFiles: number;
  /** Paths below the chosen folder. */
  unreadable: string[];
  truncated: boolean;
}

export type Storage = "original" | "mp3";

export interface ImportProgress {
  total: number;
  done: number;
  imported: number;
  duplicates: number;
  refused: number;
  failed: number;
  /** Tracks already in the library that got other tags; counted once all files are done. */
  updated: number;
}

export const REFUSAL_CODES = [
  "tooLarge",
  "unknownFormat",
  "formatMismatch",
  "unreadable",
  "noAudio",
  "multipleAudioStreams",
  "extraStreams",
  "unsupportedCodec",
  "unsupportedAudio",
  "coverTooLarge",
  "tooShort",
  "tooLong",
  "bitrateOutOfRange",
  "truncated",
  "undecodable",
  "timedOut",
  "stillWriting",
] as const;
export type RefusalCode = (typeof REFUSAL_CODES)[number];

export const FAILURE_CODES = ["tool", "io", "storage"] as const;
export type FailureCode = (typeof FAILURE_CODES)[number];

export type StopCode = "cancelled" | "noSpace" | "failed";

export interface FileProblem<T> {
  /** The path below the chosen folder. */
  path: string;
  reason: T;
}

/** What became of the playlist an import was asked to make of its folder. */
export type FolderPlaylist =
  | { state: "created"; playlist: PlaylistCard }
  /** The import stopped, or no file reached the library. */
  | { state: "skipped" }
  | { state: "failed"; error: CommandError };

export interface ImportFinished {
  progress: ImportProgress;
  refused: FileProblem<RefusalCode>[];
  failed: FileProblem<FailureCode>[];
  /** Files kept as MP3 although the original was asked for: Spotless cannot play their format. */
  converted: string[];
  stopped: StopCode | null;
  /** Null when no playlist was asked for. */
  playlist: FolderPlaylist | null;
}

export const importer = {
  /** Opens the system folder dialog; null when the user closed it. */
  chooseFolder: () => call<FolderChoice | null>("import_choose_folder"),
  scan: (folder: number) => call<ScanPreview>("import_scan", { folder }),
  /**
   * Starts importing what the last scan of `folder` found, and with `playlist` makes a playlist
   * of it afterwards; progress arrives as events.
   */
  start: (folder: number, storage: Storage, playlist: boolean) =>
    call<null>("import_start", { folder, storage, playlist }),
  /** Stops the scan or import that runs, if any. */
  cancel: () => call<null>("import_cancel"),
};

export interface ImportListeners {
  onProgress: (progress: ImportProgress) => void;
  onFinished: (report: ImportFinished) => void;
}

export function listenToImport(listeners: ImportListeners): Promise<UnlistenFn> {
  return listenAll({
    "import://progress": (progress: ImportProgress) => listeners.onProgress(progress),
    "import://finished": (report: ImportFinished) => listeners.onFinished(report),
  });
}
