// SPDX-License-Identifier: GPL-3.0-or-later
// Addresses of the `cover` scheme, which src-tauri/src/covers.rs answers.
import { convertFileSrc } from "@tauri-apps/api/core";

/** `small` is a square of up to 128 pixels, `large` one of up to 640. */
export type PictureSize = "small" | "large";

/** Where the picture of a cover is. What an address stands for never changes, but it can be gone. */
export function coverAddress(cover: string, size: PictureSize): string {
  return convertFileSrc(size === "small" ? `${cover}-small` : cover, "cover");
}
