// SPDX-License-Identifier: GPL-3.0-or-later
// Commands that choose where the library lives. Shapes match src-tauri/src/ipc.rs. The webview
// shows paths but never sends one: a folder is referred to by the id of its offer.
import { call, type CommandError } from "./invoke";

export type LibraryLocation =
  | { state: "open"; path: string; availableBytes: number | null }
  /** The first start, or a settings file that could not be read. */
  | { state: "notChosen"; settingsLost: boolean }
  /** The recorded library did not open. */
  | { state: "failed"; path: string | null; error: CommandError };

/** A folder the library can go into, shown before the user confirms it. */
export interface FolderOffer {
  id: number;
  /** Where the library goes, which may be a subfolder of the picked folder. */
  path: string;
  /** A library is there already and is opened as it is. */
  existing: boolean;
  availableBytes: number | null;
  lowSpace: boolean;
}

export const locations = {
  current: () => call<LibraryLocation>("library_location"),
  suggest: () => call<FolderOffer>("library_suggest"),
  /** Opens the system folder dialog; null when the user closed it. */
  chooseFolder: () => call<FolderOffer | null>("library_choose_folder"),
  /**
   * Opens the library in the offered folder when none is open. With a library open, records
   * the folder and restarts the application, so the promise may never settle.
   */
  use: (folder: number) => call<null>("library_use", { folder }),
  /** Opens the recorded library again after it failed. */
  retry: () => call<null>("library_retry"),
};
