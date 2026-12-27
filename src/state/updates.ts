// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { commandError, type CommandError } from "../ipc/invoke";
import { updatesSupported } from "../ipc/platform";
import { listenToUpdates, type UpdateInfo, type UpdateProgress, updater } from "../ipc/updates";

const STORAGE_KEY = "spotless.updates";
const OFF = "off";
const ON = "on";

/** Releases are looked for at start unless the user turned that off. */
export function storedCheckAtStart(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) !== OFF;
  } catch {
    return true;
  }
}

export type UpdateStep =
  | { step: "offer" }
  | { step: "downloading"; received: number; total: number | null }
  | { step: "installing" };

/** How the last check asked for in the settings stands. */
export type CheckState = "idle" | "checking" | "upToDate" | "failed";

interface UpdateStore {
  checkAtStart: boolean;
  /** The one question of this start is settled: asked, or turned off. */
  started: boolean;
  /** The newer release the last answer named. */
  release: UpdateInfo | null;
  /** The notice was put off until the next start. */
  putOff: boolean;
  check: CheckState;
  /** The page of the release could not be shown. */
  pageFailed: boolean;
  /** Whether the dialog is shown. */
  visible: boolean;
  phase: UpdateStep;
  /** The user asked to cancel and the command has not answered yet. */
  stopping: boolean;
  error: CommandError | null;
  /** Bumped by every check, so that a late answer to an earlier one is dropped. */
  attempt: number;
  setCheckAtStart: (on: boolean) => void;
  checkOnStart: () => Promise<void>;
  checkNow: () => Promise<void>;
  /** Drops what an earlier check of the settings said. */
  forget: () => void;
  later: () => void;
  openPage: () => Promise<void>;
  show: () => void;
  /** Closes the offer, or stops the download that runs. */
  cancel: () => void;
  /** Closes the dialog whatever runs, as Escape does. */
  dismiss: () => void;
  install: () => Promise<void>;
  onProgress: (progress: UpdateProgress) => void;
}

const OFFER: UpdateStep = { step: "offer" };

function ignore() {}

export const useUpdateStore = create<UpdateStore>((set, get) => {
  const begin = () => {
    const attempt = get().attempt + 1;
    set({ attempt });
    return () => get().attempt === attempt;
  };

  return {
    checkAtStart: storedCheckAtStart(),
    started: false,
    release: null,
    putOff: false,
    check: "idle",
    pageFailed: false,
    visible: false,
    phase: OFFER,
    stopping: false,
    error: null,
    attempt: 0,
    setCheckAtStart: (on) => {
      try {
        localStorage.setItem(STORAGE_KEY, on ? ON : OFF);
      } catch {
        // The choice still applies for this session.
      }
      set({ checkAtStart: on });
    },
    checkOnStart: async () => {
      if (get().started) return;
      set({ started: true });
      if (!updatesSupported() || !storedCheckAtStart()) return;
      const current = begin();
      try {
        const release = await updater.check();
        if (current()) set({ release });
      } catch {
        // Nobody asked. A check from the settings says what went wrong.
      }
    },
    checkNow: async () => {
      if (get().check === "checking") return;
      const current = begin();
      set({ check: "checking", pageFailed: false });
      try {
        const release = await updater.check();
        if (current()) set({ release, check: release === null ? "upToDate" : "idle" });
      } catch {
        if (current()) set({ check: "failed" });
      }
    },
    forget: () => set(({ check }) => ({ check: check === "checking" ? check : "idle", pageFailed: false })),
    later: () => set({ putOff: true }),
    openPage: async () => {
      set({ pageFailed: false });
      try {
        await updater.openPage();
      } catch {
        set({ pageFailed: true });
      }
    },
    show: () => set({ visible: true, error: null }),
    cancel: () => {
      const { phase, stopping } = get();
      if (phase.step === "offer") {
        set({ visible: false });
      } else if (phase.step === "downloading" && !stopping) {
        set({ stopping: true });
        updater.cancel().catch(ignore);
      }
    },
    // The browser closes the dialog on a repeated Escape whatever the page says.
    dismiss: () => {
      get().cancel();
      set({ visible: false });
    },
    install: async () => {
      if (get().phase.step !== "offer" || get().release === null) return;
      set({ phase: { step: "downloading", received: 0, total: null }, stopping: false, error: null });
      try {
        await updater.install();
      } catch (reason) {
        const code = commandError(reason);
        // A failure that crosses the user's cancel is not reported.
        if (code === "updateCancelled" || get().stopping) set({ phase: OFFER, stopping: false, visible: false });
        else set({ phase: OFFER, stopping: false, error: code, visible: true });
      }
    },
    // Events name no attempt, so only a step that waits for one takes it.
    onProgress: ({ phase: kind, received, total }) => {
      const { phase, stopping } = get();
      if (phase.step === "offer") return;
      if (kind === "installing") {
        // Too late to cancel, also for a dialog that was closed: the application is about to end.
        set({ phase: { step: "installing" }, stopping: false, visible: true });
      } else if (phase.step === "downloading" && !stopping) {
        set({ phase: { step: "downloading", received, total } });
      }
    },
  };
});

/** Follows an update for the lifetime of the window, and asks once per start for a newer release. */
export function connectUpdates(): Promise<() => void> {
  const { checkOnStart, onProgress } = useUpdateStore.getState();
  void checkOnStart();
  return listenToUpdates({ onProgress });
}
