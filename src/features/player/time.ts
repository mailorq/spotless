// SPDX-License-Identifier: GPL-3.0-or-later

/** `m:ss`, or `h:mm:ss` from one hour on; negative and invalid values show as `0:00`. */
export function formatTime(milliseconds: number | null): string {
  const total = Number.isFinite(milliseconds) && milliseconds !== null && milliseconds > 0 ? milliseconds : 0;
  const seconds = Math.floor(total / 1000);
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = String(seconds % 60).padStart(2, "0");
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}
