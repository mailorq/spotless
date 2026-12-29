// SPDX-License-Identifier: GPL-3.0-or-later
// Commands and events of updates from releases. Shapes match crates/app/src/view.rs. The webview
// sends neither a link nor a version.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listenAll } from "./events";
import { call } from "./invoke";

export interface UpdateInfo {
  version: string;
  /** The text of the release, shown as it is. */
  notes: string | null;
  /** Whether this copy can install it, or only show its page. */
  canInstall: boolean;
}

export interface UpdateProgress {
  phase: "downloading" | "installing";
  received: number;
  total: number | null;
}

export const updater = {
  /** The release newer than this application, or null when there is none. */
  check: () => call<UpdateInfo | null>("update_check"),
  /** Installs the release of the last check. On success the application ends before it answers. */
  install: () => call<null>("update_install"),
  /** Stops the download that runs, which then fails with `updateCancelled`. */
  cancel: () => call<null>("update_cancel"),
  /** Shows the page of the release of the last check in the browser. */
  openPage: () => call<null>("update_open_page"),
};

export interface UpdateListeners {
  onProgress: (progress: UpdateProgress) => void;
}

export function listenToUpdates(listeners: UpdateListeners): Promise<UnlistenFn> {
  return listenAll({
    "update://progress": (progress: UpdateProgress) => listeners.onProgress(progress),
  });
}
