// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import type { PlaylistCard } from "../ipc/playlists";

export type PlaylistDialog =
  | { kind: "create" }
  | { kind: "rename"; playlist: PlaylistCard }
  /** `from` is where the focus goes when the playlist, and what it was asked on, is gone. */
  | { kind: "delete"; playlist: PlaylistCard; from: "panel" | "view" }
  | { kind: "add"; trackIds: string[] };

interface PlaylistDialogStore {
  dialog: PlaylistDialog | null;
  /** Selector of what takes the focus once the dialog is closed; null returns it to where it was. */
  focusAfter: string | null;
  open: (dialog: PlaylistDialog) => void;
  close: (focusAfter?: string) => void;
}

export const usePlaylistDialogs = create<PlaylistDialogStore>((set) => ({
  dialog: null,
  focusAfter: null,
  open: (dialog) => set({ dialog, focusAfter: null }),
  close: (focusAfter) => set({ dialog: null, focusAfter: focusAfter ?? null }),
}));
