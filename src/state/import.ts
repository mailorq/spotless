// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import {
  type FolderChoice,
  type ImportFinished,
  type ImportProgress,
  importer,
  listenToImport,
  type ScanPreview,
  type Storage,
} from "../ipc/import";
import { commandError, type CommandError } from "../ipc/invoke";

export type ImportPhase =
  | { step: "intro" }
  | { step: "choosing" }
  | { step: "scanning"; folder: FolderChoice }
  | { step: "preview"; folder: FolderChoice; preview: ScanPreview }
  | { step: "starting"; folder: FolderChoice; preview: ScanPreview }
  | {
      step: "importing";
      folder: FolderChoice | null;
      /** What the scan skipped, which the report repeats; unknown when the import was not started here. */
      preview: ScanPreview | null;
      progress: ImportProgress;
      stopping: boolean;
    }
  | { step: "finished"; folder: FolderChoice | null; preview: ScanPreview | null; report: ImportFinished };

interface ImportStore {
  /** Whether the import dialog is shown; an import goes on while it is hidden. */
  visible: boolean;
  phase: ImportPhase;
  /** The choice of the import at hand. */
  storage: Storage;
  /** Whether the import at hand ends with a playlist of the folder. */
  playlist: boolean;
  /** What every import starts with, kept across starts. */
  defaultStorage: Storage;
  /** The last command that failed in the current step. */
  error: CommandError | null;
  /** Bumped by every step the user starts, so a late answer to an earlier one is dropped. */
  attempt: number;
  show: () => void;
  hide: () => void;
  choose: () => Promise<void>;
  stopScan: () => void;
  setStorage: (storage: Storage) => void;
  setPlaylist: (playlist: boolean) => void;
  setDefaultStorage: (storage: Storage) => void;
  start: () => Promise<void>;
  stop: () => void;
  /** Stops a scan or import this window did not start, after `importRunning`. */
  stopOther: () => void;
  again: () => void;
  onProgress: (progress: ImportProgress) => void;
  onFinished: (report: ImportFinished) => void;
}

const INTRO: ImportPhase = { step: "intro" };
const STORAGE_KEY = "spotless.storage";
const STORAGES: readonly Storage[] = ["original", "mp3"];

export function storedStorage(): Storage {
  try {
    const value = localStorage.getItem(STORAGE_KEY);
    return STORAGES.find((storage) => storage === value) ?? "original";
  } catch {
    return "original";
  }
}

function ignore() {}

function folderOf(phase: ImportPhase): FolderChoice | null {
  return "folder" in phase ? phase.folder : null;
}

function previewOf(phase: ImportPhase): ScanPreview | null {
  return "preview" in phase ? phase.preview : null;
}

export const useImportStore = create<ImportStore>((set, get) => {
  const begin = () => {
    const attempt = get().attempt + 1;
    set({ attempt });
    return () => get().attempt === attempt;
  };

  const defaultStorage = storedStorage();

  return {
    visible: false,
    phase: INTRO,
    storage: defaultStorage,
    playlist: false,
    defaultStorage,
    error: null,
    attempt: 0,
    // A choice on the screen stays; any other opening starts from the default.
    show: () =>
      set(({ phase, storage, defaultStorage }) => ({
        visible: true,
        storage: phase.step === "preview" || phase.step === "starting" ? storage : defaultStorage,
      })),
    hide: () => {
      const { phase } = get();
      if (phase.step === "scanning") {
        begin();
        importer.cancel().catch(ignore);
        set({ phase: INTRO, error: null });
      } else if (phase.step === "finished") {
        set({ phase: INTRO, error: null });
      }
      set({ visible: false });
    },
    choose: async () => {
      const current = begin();
      // The next import after a finished one starts from the default as well.
      set(({ phase, storage, defaultStorage }) => ({
        phase: { step: "choosing" },
        error: null,
        storage: phase.step === "finished" ? defaultStorage : storage,
      }));
      let folder: FolderChoice | null;
      try {
        folder = await importer.chooseFolder();
      } catch (reason) {
        if (current()) set({ phase: INTRO, error: commandError(reason) });
        return;
      }
      if (!current()) return;
      if (folder === null) {
        set({ phase: INTRO });
        return;
      }
      set({ phase: { step: "scanning", folder }, playlist: false });
      try {
        const preview = await importer.scan(folder.id);
        if (current()) set({ phase: { step: "preview", folder, preview } });
      } catch (reason) {
        const error = commandError(reason);
        if (current()) set({ phase: INTRO, error: error === "scanCancelled" ? null : error });
      }
    },
    stopScan: () => {
      if (get().phase.step === "scanning") {
        importer.cancel().catch(ignore);
      }
    },
    setStorage: (storage) => set({ storage }),
    setPlaylist: (playlist) => set({ playlist }),
    setDefaultStorage: (storage) => {
      try {
        localStorage.setItem(STORAGE_KEY, storage);
      } catch {
        // The choice still applies for this session.
      }
      set({ defaultStorage: storage });
    },
    start: async () => {
      const { phase, storage, playlist } = get();
      if (phase.step !== "preview") return;
      const current = begin();
      set({ phase: { ...phase, step: "starting" }, error: null });
      try {
        await importer.start(phase.folder.id, storage, playlist);
      } catch (reason) {
        if (current() && get().phase.step === "starting") {
          set({ phase, error: commandError(reason) });
        }
        return;
      }
      // Progress or even the report can arrive before the command returns.
      if (get().phase.step === "starting") {
        const progress = { total: phase.preview.audioFiles, done: 0, imported: 0, duplicates: 0, refused: 0, failed: 0, updated: 0 };
        set({ phase: { step: "importing", folder: phase.folder, preview: phase.preview, progress, stopping: false } });
      }
    },
    stop: () => {
      const { phase } = get();
      if (phase.step === "importing" && !phase.stopping) {
        set({ phase: { ...phase, stopping: true } });
        importer.cancel().catch(ignore);
      }
    },
    stopOther: () => {
      importer.cancel().catch(ignore);
      set({ error: null });
    },
    again: () => {
      begin();
      set({ phase: INTRO, error: null });
    },
    onProgress: (progress) => {
      const { phase } = get();
      if (phase.step === "importing") {
        set({ phase: { ...phase, progress } });
      } else {
        set({
          phase: { step: "importing", folder: folderOf(phase), preview: previewOf(phase), progress, stopping: false },
          error: null,
        });
      }
    },
    onFinished: (report) => {
      const { phase } = get();
      set({ phase: { step: "finished", folder: folderOf(phase), preview: previewOf(phase), report }, error: null });
    },
  };
});

/** Follows import events for the lifetime of the window. */
export function connectImport(): Promise<() => void> {
  const { onProgress, onFinished } = useImportStore.getState();
  return listenToImport({ onProgress, onFinished });
}
