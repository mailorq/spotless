// SPDX-License-Identifier: GPL-3.0-or-later
import type { CommandError } from "../ipc/invoke";
import type { MessageKey } from "./messages";

/** The message for every command error code. Unknown rejections arrive as `playerUnavailable`. */
export const ERROR_MESSAGE: Record<CommandError, MessageKey> = {
  invalidInput: "error.invalidInput",
  playerUnavailable: "error.unexpected",
  libraryUnavailable: "library.unavailable",
  libraryLocked: "library.locked",
  libraryTooNew: "library.tooNew",
  libraryNotChosen: "library.notChosen",
  libraryMissing: "library.missing",
  libraryDamaged: "library.damaged",
  networkFolder: "error.networkFolder",
  folderTaken: "error.folderTaken",
  folderReserved: "error.folderReserved",
  libraryBusy: "error.libraryBusy",
  storageFailed: "error.storageFailed",
  importUnavailable: "error.importUnavailable",
  importRunning: "error.importRunning",
  folderUnavailable: "error.folderUnavailable",
  scanCancelled: "error.scanCancelled",
  downloadFailed: "error.downloadFailed",
  wrongArchive: "error.wrongArchive",
  noSpace: "error.noSpace",
  installFailed: "error.installFailed",
  toolsCancelled: "error.toolsCancelled",
  toolsBusy: "error.toolsBusy",
  updateCheckFailed: "error.updateCheckFailed",
  updateDownloadFailed: "error.updateDownloadFailed",
  updateRefused: "error.updateRefused",
  updateCancelled: "error.updateCancelled",
  updateBusy: "error.updateBusy",
  updateNotStarted: "error.updateNotStarted",
  updateOtherWindow: "error.updateOtherWindow",
  playlistMissing: "error.playlistMissing",
  listChanged: "error.listChanged",
  playlistFull: "error.playlistFull",
  playlistName: "error.playlistName",
  logUnavailable: "error.logUnavailable",
  pictureRefused: "error.pictureRefused",
  dialogUnavailable: "error.dialogUnavailable",
};

/** The same for actions on tracks and playlists, where a refused argument is not about a folder. */
export function actionError(code: CommandError): MessageKey {
  return code === "invalidInput" ? "error.unexpected" : ERROR_MESSAGE[code];
}

/** The same for an installation of an update, which the import and ffmpeg hold back. */
export function updateError(code: CommandError): MessageKey {
  if (code === "importRunning") return "error.updateImportRunning";
  if (code === "toolsBusy") return "error.updateToolsBusy";
  return actionError(code);
}
