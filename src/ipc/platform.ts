// SPDX-License-Identifier: GPL-3.0-or-later

/** Releases are looked for only where there is a package that updates itself (docs/decisions/updates.md). */
export function updatesSupported(userAgent = navigator.userAgent): boolean {
  return userAgent.includes("Windows NT");
}
