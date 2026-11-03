// SPDX-License-Identifier: GPL-3.0-or-later
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Handlers = Record<string, (payload: never) => void>;

/**
 * Subscribes to every event in `handlers`; the returned function removes every listener.
 * When one subscription fails, the ones that succeeded are removed before the failure is thrown.
 */
export async function listenAll(handlers: Handlers): Promise<UnlistenFn> {
  const results = await Promise.allSettled(
    Object.entries(handlers).map(([name, handler]) =>
      listen<never>(name, (event) => handler(event.payload)),
    ),
  );
  const unlisten = results.flatMap((result) => (result.status === "fulfilled" ? [result.value] : []));
  const failure = results.find((result) => result.status === "rejected");
  if (failure) {
    unlisten.forEach((stop) => stop());
    throw failure.reason;
  }
  return () => unlisten.forEach((stop) => stop());
}
