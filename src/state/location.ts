// SPDX-License-Identifier: GPL-3.0-or-later
import { create } from "zustand";
import { commandError, type CommandError } from "../ipc/invoke";
import { type FolderOffer, type LibraryLocation, locations, type UseOutcome } from "../ipc/location";

/** The command that runs; the buttons wait for it. */
export type LocationBusy = "suggesting" | "choosing" | "using" | "retrying";

interface LocationStore {
  /** `null` until the Rust side answers for the first time. */
  location: LibraryLocation | null;
  /** Why the location could not be read; only shown while it is unknown. */
  loadError: CommandError | null;
  /** The folder shown before the user confirms it. */
  offer: FolderOffer | null;
  busy: LocationBusy | null;
  /** The last command about the offer that failed. */
  error: CommandError | null;
  /** How often the recorded library failed again, so that every failure is announced anew. */
  failures: number;
  /** A library was open, the new folder is recorded and the application starts again. */
  restarting: boolean;
  /** The library opened in this window after the first-run screen. */
  openedHere: boolean;
  /** Bumped by every command about the offer, so a late answer to an earlier one is dropped. */
  attempt: number;
  /** Bumped by every read of the location, for the same reason. */
  reads: number;
  load: () => Promise<void>;
  suggest: () => Promise<void>;
  choose: () => Promise<void>;
  use: () => Promise<void>;
  retry: () => Promise<void>;
  /** Forgets the offer and drops the answers still on their way. */
  reset: () => void;
}

export const useLocationStore = create<LocationStore>((set, get) => {
  const begin = () => {
    const attempt = get().attempt + 1;
    set({ attempt });
    return () => get().attempt === attempt;
  };

  /** Reads the location again once a library opened; the screen follows the answer. */
  const opened = async () => {
    set({ openedHere: true });
    await get().load();
    set({ busy: null, offer: null });
  };

  return {
    location: null,
    loadError: null,
    offer: null,
    busy: null,
    error: null,
    failures: 0,
    restarting: false,
    openedHere: false,
    attempt: 0,
    reads: 0,
    load: async () => {
      const asked = get().reads + 1;
      set({ reads: asked, loadError: null });
      try {
        const location = await locations.current();
        if (get().reads === asked) set({ location });
      } catch (reason) {
        if (get().reads === asked) set({ loadError: commandError(reason) });
      }
    },
    suggest: async () => {
      // One suggestion at a time: the Rust side keeps only the folder it offered last.
      if (get().busy !== null) return;
      const current = begin();
      set({ busy: "suggesting", error: null });
      try {
        const offer = await locations.suggest();
        if (current()) set({ busy: null, offer });
      } catch (reason) {
        if (current()) set({ busy: null, error: commandError(reason) });
      }
    },
    choose: async () => {
      if (get().busy !== null) return;
      const current = begin();
      set({ busy: "choosing", error: null });
      try {
        const offer = await locations.chooseFolder();
        if (!current()) return;
        // A closed dialog or a refused folder leaves the earlier offer, which the Rust side still holds.
        set(offer === null ? { busy: null } : { busy: null, offer });
      } catch (reason) {
        if (current()) set({ busy: null, error: commandError(reason) });
      }
    },
    use: async () => {
      const { offer, location, busy } = get();
      if (offer === null || busy !== null) return;
      const switching = location?.state === "open";
      const current = begin();
      set({ busy: "using", error: null, restarting: switching });
      let outcome: UseOutcome;
      try {
        outcome = await locations.use(offer.id);
      } catch (reason) {
        if (!current()) return;
        const error = commandError(reason);
        // `invalidInput` means the Rust side no longer knows this offer, so it cannot be used again.
        set({ busy: null, restarting: false, error, offer: error === "invalidInput" ? null : offer });
        return;
      }
      if (!current()) return;
      // The application restarts into the new folder; the window stays as it is until then.
      if (outcome === "restarting") return;
      if (outcome === "current") {
        set({ busy: null, restarting: false, offer: null });
        return;
      }
      await opened();
    },
    retry: async () => {
      if (get().busy !== null) return;
      const current = begin();
      set({ busy: "retrying", error: null });
      try {
        await locations.retry();
      } catch {
        if (!current()) return;
        // The settings were read again, so the folder or the reason may have changed. The screen
        // is free before the answer, so a first start it turns into can suggest a folder.
        set(({ failures }) => ({ busy: null, failures: failures + 1 }));
        await get().load();
        return;
      }
      if (current()) await opened();
    },
    reset: () => {
      begin();
      set({ offer: null, busy: null, error: null, restarting: false });
    },
  };
});
