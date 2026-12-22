// SPDX-License-Identifier: GPL-3.0-or-later

/** Ctrl, or Cmd on macOS. */
export function hasCommand(event: { ctrlKey: boolean; metaKey: boolean }): boolean {
  return event.ctrlKey || event.metaKey;
}

/** A letter key by what it types, or by its place on a keyboard that types another alphabet. */
export function isLetter(event: { key: string; code: string }, letter: string): boolean {
  if (/^[a-z]$/i.test(event.key)) return event.key.toLowerCase() === letter;
  return event.code === `Key${letter.toUpperCase()}`;
}
