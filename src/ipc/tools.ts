// SPDX-License-Identifier: GPL-3.0-or-later
// Commands and events of the ffmpeg installation. Shapes match crates/app/src/view.rs. The
// webview sends neither a link nor a path.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listenAll } from "./events";
import { call } from "./invoke";

export type ToolsState = "ready" | "missing" | "unsupported";

/** What the user is told before the download. */
export interface ToolsOffer {
  source: string;
  /** The archive, for a user who fetches it elsewhere. */
  url: string;
  downloadBytes: number;
  installedBytes: number;
  license: string;
}

export interface ToolsStatus {
  state: ToolsState;
  offer: ToolsOffer | null;
}

export interface ToolsProgress {
  /** `installing`: the archive is checked and unpacked. */
  phase: "downloading" | "installing";
  received: number;
  total: number;
}

export const installer = {
  status: () => call<ToolsStatus>("tools_status"),
  /** Resolves once the tools are installed; progress arrives as events. */
  download: () => call<null>("tools_download"),
  /** Opens the system file dialog; false when the user closed it. */
  pickArchive: () => call<boolean>("tools_pick_archive"),
  /** Stops the download or installation that runs, which then fails with `toolsCancelled`. */
  cancel: () => call<null>("tools_cancel"),
};

export interface ToolsListeners {
  onProgress: (progress: ToolsProgress) => void;
}

export function listenToTools(listeners: ToolsListeners): Promise<UnlistenFn> {
  return listenAll({
    "tools://progress": (progress: ToolsProgress) => listeners.onProgress(progress),
  });
}
