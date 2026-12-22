// SPDX-License-Identifier: GPL-3.0-or-later

let last: Promise<void> = Promise.resolve();
let waiting = 0;

/** Sends changes strictly one after another: calls that overlap may finish in any order. */
export function inTurn<T>(change: () => Promise<T>): Promise<T> {
  waiting += 1;
  const result = last.then(change);
  last = result.then(
    () => {
      waiting -= 1;
    },
    () => {
      waiting -= 1;
    },
  );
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
