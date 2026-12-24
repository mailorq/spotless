// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useState } from "react";

type Key = string | number;

/**
 * The entry that takes the only tab stop of a list that renders all its entries: the one that had
 * the focus last, wherever it is by now, or the one in its place once it is gone.
 */
export function useTabStop(keys: readonly Key[], first: Key | null = null) {
  const [stop, setStop] = useState<{ key: Key | null; index: number }>({ key: first, index: 0 });
  const found = stop.key === null ? -1 : keys.indexOf(stop.key);
  const index = found >= 0 ? found : Math.max(0, Math.min(stop.index, keys.length - 1));
  const key = keys[index] ?? null;
  if (key !== null && (key !== stop.key || index !== stop.index)) setStop({ key, index });
  const moveStop = useCallback((key: Key, index: number) => setStop({ key, index }), []);
  return [index, moveStop] as const;
}
