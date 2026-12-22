// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import type { CommandError } from "../ipc/invoke";

/** A short message about something that already happened: what was done, or why it was not. */
export type Notice = { id: number } & ({ text: string } | { error: CommandError });

interface NoticeStore {
  /** Only the newest is shown. */
  notice: Notice | null;
  /** Said to screen readers only, about something that is plain to see in the window. */
  announcement: { id: number; text: string } | null;
  say: (text: string) => void;
  fail: (error: CommandError) => void;
  /** Returns the id to retract it by. */
  announce: (text: string) => number;
  /** Takes back an announcement that no longer holds, unless something else was said since. */
  retract: (id: number) => void;
  dismiss: () => void;
}

let lastId = 0;

/** Tells whether anything was said since an earlier call. */
export const lastNoticeId = () => lastId;

export const useNoticeStore = create<NoticeStore>((set) => ({
  notice: null,
  announcement: null,
  say: (text) => set({ notice: { id: (lastId += 1), text }, announcement: null }),
  fail: (error) => set({ notice: { id: (lastId += 1), error }, announcement: null }),
  announce: (text) => {
    lastId += 1;
    set({ announcement: { id: lastId, text } });
    return lastId;
  },
  // An empty one takes its place, or the notice before it would be read out again.
  retract: (id) =>
    set(({ announcement }) => (announcement?.id === id ? { announcement: { id: (lastId += 1), text: "" } } : {})),
  dismiss: () => set({ notice: null }),
}));
