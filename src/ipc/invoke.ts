// SPDX-License-Identifier: GPL-3.0-or-later
// The only place that calls Rust commands. Codes match `CommandError` in crates/app/src/view.rs.
import { invoke } from "@tauri-apps/api/core";

export const COMMAND_ERRORS = [
  "invalidInput",
  "playerUnavailable",
  "libraryUnavailable",
  "libraryLocked",
  "libraryTooNew",
  "libraryNotChosen",
  "libraryMissing",
  "libraryDamaged",
  "networkFolder",
  "folderTaken",
  "folderReserved",
  "libraryBusy",
  "storageFailed",
  "importUnavailable",
  "importRunning",
  "folderUnavailable",
  "scanCancelled",
  "downloadFailed",
  "wrongArchive",
  "noSpace",
  "installFailed",
  "toolsCancelled",
  "toolsBusy",
  "updateCheckFailed",
  "updateDownloadFailed",
  "updateRefused",
  "updateCancelled",
  "updateBusy",
  "updateNotStarted",
  "updateOtherWindow",
  "playlistMissing",
  "listChanged",
  "playlistFull",
  "playlistName",
  "logUnavailable",
  "pictureRefused",
  "dialogUnavailable",
] as const;

export type CommandError = (typeof COMMAND_ERRORS)[number];

/** Rejections carry a stable code; anything else from the Rust side is reported as unavailable. */
export function commandError(reason: unknown): CommandError {
  return COMMAND_ERRORS.find((code) => code === reason) ?? "playerUnavailable";
}

export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (reason) {
    throw commandError(reason);
  }
}
