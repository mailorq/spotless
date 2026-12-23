// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { commandError, type CommandError } from "../ipc/invoke";
import {
  installer,
  listenToTools,
  type ToolsOffer,
  type ToolsProgress,
  type ToolsState,
  type ToolsStatus,
} from "../ipc/tools";
import { useImportStore } from "./import";

const STORAGE_KEY = "spotless.toolsOffer";
const DISMISSED = "dismissed";

export type InstallPhase =
  | { step: "offer" }
  | { step: "declined" }
  /** The file dialog of the Rust side is open. */
  | { step: "choosing" }
  | { step: "downloading"; received: number; total: number }
  | { step: "installing" }
  | { step: "done" };

interface ToolsStore {
  /** `unknown` until the Rust side answers; the import buttons then act as if the tools were there. */
  state: ToolsState | "unknown";
  offer: ToolsOffer | null;
  /** Whether the window is shown; an installation goes on while it is hidden. */
  visible: boolean;
  phase: InstallPhase;
  /** The user asked to cancel and the command has not answered yet. */
  stopping: boolean;
  error: CommandError | null;
  attempt: number;
  check: () => Promise<void>;
  show: () => void;
  hide: () => void;
  decline: () => void;
  back: () => void;
  download: () => Promise<void>;
  pickArchive: () => Promise<void>;
  cancel: () => void;
  onProgress: (progress: ToolsProgress) => void;
}

const OFFER: InstallPhase = { step: "offer" };

function ignore() {}

function offerDismissed(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === DISMISSED;
  } catch {
    return false;
  }
}

function rememberDismissal() {
  try {
    localStorage.setItem(STORAGE_KEY, DISMISSED);
  } catch {
    // The offer opens again at the next start.
  }
}

export const useToolsStore = create<ToolsStore>((set, get) => {
  const begin = () => {
    const attempt = get().attempt + 1;
    set({ attempt });
    return () => get().attempt === attempt;
  };

  const install = async (first: InstallPhase, command: () => Promise<boolean>) => {
    if (get().phase.step !== "offer") return;
    const current = begin();
    set({ phase: first, stopping: false, error: null });
    let installed: boolean;
    try {
      installed = await command();
    } catch (reason) {
      const code = commandError(reason);
      // A failure that crosses the user's cancel is not reported.
      const quiet = code === "toolsCancelled" || get().stopping;
      if (current()) set({ phase: OFFER, stopping: false, error: quiet ? null : code });
      return;
    }
    if (!current()) return;
    // An installation that finished despite a cancel still counts.
    set(installed ? { state: "ready", phase: { step: "done" }, stopping: false } : { phase: OFFER });
  };

  return {
    state: "unknown",
    offer: null,
    visible: false,
    phase: OFFER,
    stopping: false,
    error: null,
    attempt: 0,
    check: async () => {
      const asked = get().attempt;
      let status: ToolsStatus;
      try {
        status = await installer.status();
      } catch {
        return;
      }
      // An installation started meanwhile knows more than this answer.
      if (get().attempt !== asked) return;
      set({ state: status.state, offer: status.offer });
      const unasked = status.state === "missing" && status.offer !== null && !offerDismissed();
      if (unasked && !useImportStore.getState().visible) set({ visible: true });
    },
    show: () => set({ visible: true }),
    hide: () => {
      const { step } = get().phase;
      if (step === "downloading" || step === "installing") {
        set({ visible: false });
        return;
      }
      if (step !== "done") rememberDismissal();
      // While the file dialog is open the attempt goes on.
      set(step === "choosing" ? { visible: false } : { visible: false, phase: OFFER, error: null });
    },
    decline: () => {
      if (get().phase.step !== "offer") return;
      rememberDismissal();
      set({ phase: { step: "declined" }, error: null });
    },
    back: () => {
      if (get().phase.step === "declined") set({ phase: OFFER });
    },
    download: () =>
      install({ step: "downloading", received: 0, total: get().offer?.downloadBytes ?? 0 }, async () => {
        await installer.download();
        return true;
      }),
    pickArchive: () => install({ step: "choosing" }, installer.pickArchive),
    cancel: () => {
      const { phase, stopping } = get();
      if ((phase.step === "downloading" || phase.step === "installing") && !stopping) {
        set({ stopping: true });
        installer.cancel().catch(ignore);
      }
    },
    // Events name no attempt, so only a step that waits for one takes it.
    onProgress: ({ phase: kind, received, total }) => {
      const { phase, stopping } = get();
      if (stopping) return;
      if (kind === "installing") {
        if (phase.step === "downloading" || phase.step === "choosing") set({ phase: { step: "installing" } });
      } else if (phase.step === "downloading") {
        set({ phase: { step: "downloading", received, total } });
      }
    },
  };
});

/** Whether import waits for ffmpeg and ffprobe that can be installed. */
function toolsMissing(): boolean {
  const { state, offer } = useToolsStore.getState();
  return state === "missing" && offer !== null;
}

/** The offer is on the screen and nothing was started from it. */
function offering(): boolean {
  const { visible, phase } = useToolsStore.getState();
  return visible && (phase.step === "offer" || phase.step === "declined");
}

/** Looks again for tools that were missing, and puts the import in the place of the offer. */
async function importWhenBack() {
  // During an installation the answer would come only after it.
  if (!offering()) return;
  await useToolsStore.getState().check();
  if (useToolsStore.getState().state !== "ready" || !offering()) return;
  useToolsStore.setState({ visible: false, phase: OFFER, error: null });
  openImport();
}

/** What the import buttons do: without the tools the way leads through the offer to install them. */
export function openImport() {
  if (toolsMissing()) {
    useToolsStore.getState().show();
    void importWhenBack();
    return;
  }
  // A success nobody opened the window for is old news once the import opens.
  if (useToolsStore.getState().phase.step === "done") useToolsStore.setState({ phase: OFFER });
  useImportStore.getState().show();
}

/**
 * Leads to the offer after a command found no ffmpeg, which can have gone since the last look.
 * False when there is none to offer.
 */
export async function offerTools(): Promise<boolean> {
  if (!toolsMissing()) await useToolsStore.getState().check();
  if (!toolsMissing()) return false;
  if (useToolsStore.getState().phase.step === "done") useToolsStore.setState({ phase: OFFER });
  useToolsStore.getState().show();
  return true;
}

/**
 * Picks the folder to import. Without a working ffmpeg the offer to install it takes the place of
 * the import, also when ffmpeg stopped working since the import opened.
 */
export async function chooseFolder(): Promise<void> {
  await useImportStore.getState().choose();
  const { visible, error } = useImportStore.getState();
  if (!visible || error !== "importUnavailable") return;
  if (!toolsMissing()) await useToolsStore.getState().check();
  if (!toolsMissing()) return;
  useImportStore.setState({ visible: false, error: null });
  await offerTools();
}

/** Asks what there is and follows the installation for the lifetime of the window. */
export function connectTools(): Promise<() => void> {
  const { check, onProgress } = useToolsStore.getState();
  void check();
  return listenToTools({ onProgress });
}
