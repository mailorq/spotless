// SPDX-License-Identifier: GPL-3.0-or-later
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

/**
 * What is around the page, as `create_main_window` in src-tauri/src/lib.rs sets it: `none` on
 * Windows, where the page draws the top of the window with its buttons, `buttons` on macOS, whose
 * own ones lie over the page, and the whole `system` frame elsewhere.
 */
export type WindowFrame = "none" | "buttons" | "system";

export function windowFrame(userAgent = navigator.userAgent): WindowFrame {
  if (userAgent.includes("Windows NT")) return "none";
  return userAgent.includes("Macintosh") ? "buttons" : "system";
}

/**
 * Makes an element move the window, and maximize it with a double click, except where one of its
 * controls is. The script of Tauri reads this, see src/window/scripts/drag.js of the crate.
 */
export function dragRegion(): { "data-tauri-drag-region"?: string } {
  return windowFrame() === "system" ? {} : { "data-tauri-drag-region": "deep" };
}

/** Each of them is granted by name in src-tauri/capabilities/windows.json. */
export const appWindow = {
  minimize: () => getCurrentWindow().minimize(),
  toggleMaximize: () => getCurrentWindow().toggleMaximize(),
  /** Asks to close, like the button of a system frame. */
  close: () => getCurrentWindow().close(),
  isMaximized: () => getCurrentWindow().isMaximized(),
};

/** Starts the page anew. The player and the library are on the Rust side and go on. */
export function reloadPage() {
  window.location.reload();
}

/** Follows every change of the size, also one made by a key of the system or by snapping. */
export function listenToSize(onChanged: () => void): Promise<UnlistenFn> {
  return getCurrentWindow().onResized(onChanged);
}
