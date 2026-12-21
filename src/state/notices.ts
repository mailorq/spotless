// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import type { CommandError } from "../ipc/invoke";

/** A short message about something that already happened: what was done, or why it was not. */
export type Notice = { id: number } & ({ text: string } | { error: CommandError });

interface NoticeStore {
  /** Only the newest is shown. */
  notice: Notice | null;
  say: (text: string) => void;
  fail: (error: CommandError) => void;
  dismiss: () => void;
}

let lastId = 0;

export const useNoticeStore = create<NoticeStore>((set) => ({
  notice: null,
  say: (text) => set({ notice: { id: (lastId += 1), text } }),
  fail: (error) => set({ notice: { id: (lastId += 1), error } }),
  dismiss: () => set({ notice: null }),
}));
