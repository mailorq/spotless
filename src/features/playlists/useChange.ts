// SPDX-License-Identifier: GPL-3.0-or-later
import { useRef, useState } from "react";
import { commandError, type CommandError } from "../../ipc/invoke";
import { useNoticeStore } from "../../state/notices";
import { type PlaylistDialog, usePlaylistDialogs } from "../../state/playlistDialogs";

/**
 * Runs the change a dialog asks for. The dialog can be closed before the answer: `done` learns
 * whether it is still open, and a failure that it cannot show any more becomes a notice.
 */
export function useChange(dialog: PlaylistDialog) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const running = useRef(false);

  const run = async <T>(change: () => Promise<T>, done: (result: T, open: boolean) => void) => {
    if (running.current) return;
    running.current = true;
    setBusy(true);
    setError(null);
    const isOpen = () => usePlaylistDialogs.getState().dialog === dialog;
    try {
      const result = await change();
      done(result, isOpen());
    } catch (reason) {
      const code = commandError(reason);
      if (isOpen()) setError(code);
      else useNoticeStore.getState().fail(code);
    } finally {
      running.current = false;
      setBusy(false);
    }
  };
  return { busy, error, run, clearError: () => setError(null) };
}
