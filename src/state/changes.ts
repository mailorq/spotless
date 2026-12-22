// SPDX-License-Identifier: GPL-3.0-or-later

let last: Promise<void> = Promise.resolve();
let waiting = 0;
let version = 0;
const followers = new Set<() => void>();

/** Sends changes strictly one after another: calls that overlap may finish in any order. */
export function inTurn<T>(change: () => Promise<T>): Promise<T> {
  waiting += 1;
  const result = last.then(change);
  const answered = () => {
    waiting -= 1;
    libraryChanged();
  };
  // A refusal says that the lists on the screen are older than the library.
  last = result.then(answered, answered);
  return result;
}

/** Whether more changes were sent after the one that is being answered. */
export function changesFollow(): boolean {
  return waiting > 1;
}

/** Resolves once the changes sent so far are answered; null when there are none. */
export function changesSettled(): Promise<void> | null {
  return waiting === 0 ? null : last;
}

/** Grows with every import and every change sent from this window. */
export function libraryVersion(): number {
  return version;
}

export function libraryChanged() {
  version += 1;
  followers.forEach((follower) => follower());
}

/** Calls back after every growth of the version; the returned function stops that. */
export function followLibrary(follower: () => void): () => void {
  followers.add(follower);
  return () => followers.delete(follower);
}
