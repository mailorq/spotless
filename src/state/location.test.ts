// SPDX-License-Identifier: GPL-3.0-or-later
import { type FolderOffer, type LibraryLocation, locations, type UseOutcome } from "../ipc/location";
import { useLocationStore } from "./location";

vi.mock("../ipc/location", () => ({
  locations: { current: vi.fn(), suggest: vi.fn(), chooseFolder: vi.fn(), use: vi.fn(), retry: vi.fn() },
}));

const suggested: FolderOffer = { id: 1, path: "C:\\Spotless\\library", existing: false, availableBytes: 1000, lowSpace: false };
const picked: FolderOffer = { id: 2, path: "D:\\Music\\Spotless", existing: true, availableBytes: 5000, lowSpace: true };
const open: LibraryLocation = { state: "open", path: "D:\\Music\\Spotless", availableBytes: 5000 };
const firstStart: LibraryLocation = { state: "notChosen", settingsLost: false };
const failed: LibraryLocation = { state: "failed", path: "E:\\Music", error: "libraryMissing" };

const state = () => useLocationStore.getState();

/** A command that answers when the test says so. */
function pending<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

describe("library location state", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLocationStore.setState({
      location: firstStart,
      loadError: null,
      offer: null,
      busy: null,
      error: null,
      failures: 0,
      restarting: false,
      openedHere: false,
    });
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(locations.suggest).mockResolvedValue(suggested);
    vi.mocked(locations.chooseFolder).mockResolvedValue(picked);
    vi.mocked(locations.use).mockResolvedValue("opened");
    vi.mocked(locations.retry).mockResolvedValue(null);
  });

  it("keeps the answer of the latest read only", async () => {
    const first = pending<LibraryLocation>();
    vi.mocked(locations.current).mockReturnValueOnce(first.promise);
    const reading = state().load();
    await state().load();
    expect(state().location).toEqual(open);
    first.resolve(failed);
    await reading;
    expect(state().location).toEqual(open);
  });

  it("says why the location could not be read and clears that on the next read", async () => {
    vi.mocked(locations.current).mockRejectedValueOnce("playerUnavailable");
    await state().load();
    expect(state().loadError).toBe("playerUnavailable");
    expect(state().location).toEqual(firstStart);
    await state().load();
    expect(state().loadError).toBeNull();
    expect(state().location).toEqual(open);
  });

  it("asks for one suggestion at a time and reports when there is none", async () => {
    const suggestion = pending<FolderOffer>();
    vi.mocked(locations.suggest).mockReturnValueOnce(suggestion.promise);
    const first = state().suggest();
    await state().suggest();
    await state().choose();
    expect(locations.suggest).toHaveBeenCalledOnce();
    expect(locations.chooseFolder).not.toHaveBeenCalled();
    expect(state().busy).toBe("suggesting");
    suggestion.resolve(suggested);
    await first;
    expect(state()).toMatchObject({ busy: null, offer: suggested, error: null });

    useLocationStore.setState({ offer: null });
    vi.mocked(locations.suggest).mockRejectedValueOnce("libraryUnavailable");
    await state().suggest();
    expect(state()).toMatchObject({ busy: null, offer: null, error: "libraryUnavailable" });
  });

  it("keeps the earlier offer when the folder dialog is closed or the folder is refused", async () => {
    await state().suggest();
    vi.mocked(locations.chooseFolder).mockResolvedValueOnce(null);
    await state().choose();
    expect(state()).toMatchObject({ busy: null, offer: suggested, error: null });

    for (const code of ["networkFolder", "folderTaken", "folderUnavailable"]) {
      vi.mocked(locations.chooseFolder).mockRejectedValueOnce(code);
      await state().choose();
      expect(state()).toMatchObject({ busy: null, offer: suggested, error: code });
    }

    await state().choose();
    expect(state()).toMatchObject({ offer: picked, error: null });
  });

  it("opens the library in the offered folder and reads where it is", async () => {
    await state().suggest();
    vi.mocked(locations.current).mockResolvedValue(open);
    await state().use();
    expect(locations.use).toHaveBeenCalledWith(1);
    expect(locations.current).toHaveBeenCalledOnce();
    expect(state()).toMatchObject({ location: open, busy: null, offer: null, openedHere: true, restarting: false });
  });

  it("keeps the offer and the reason when the library cannot go there", async () => {
    await state().suggest();
    for (const code of ["folderTaken", "libraryLocked", "libraryMissing", "storageFailed"]) {
      vi.mocked(locations.use).mockRejectedValueOnce(code);
      await state().use();
      expect(state()).toMatchObject({ busy: null, offer: suggested, error: code, location: firstStart });
    }
    expect(locations.current).not.toHaveBeenCalled();
  });

  it("drops an offer the Rust side no longer knows", async () => {
    await state().suggest();
    vi.mocked(locations.use).mockRejectedValueOnce("invalidInput");
    await state().use();
    expect(state()).toMatchObject({ offer: null, error: "invalidInput" });
    await state().use();
    expect(locations.use).toHaveBeenCalledOnce();
  });

  it("waits for the restart when a library is open, and stops waiting when it fails", async () => {
    useLocationStore.setState({ location: open, offer: picked });
    const switching = pending<UseOutcome>();
    vi.mocked(locations.use).mockReturnValueOnce(switching.promise);
    const using = state().use();
    expect(state()).toMatchObject({ busy: "using", restarting: true });
    await state().use();
    expect(locations.use).toHaveBeenCalledOnce();
    switching.resolve("restarting");
    await using;
    // The application ends and starts again; until then the window says so.
    expect(state()).toMatchObject({ busy: "using", restarting: true, openedHere: false });
    expect(locations.current).not.toHaveBeenCalled();

    state().reset();
    useLocationStore.setState({ offer: picked });
    vi.mocked(locations.use).mockRejectedValueOnce("storageFailed");
    await state().use();
    expect(state()).toMatchObject({ busy: null, restarting: false, error: "storageFailed", offer: picked });
  });

  it("lets go when the chosen folder is the library that is open", async () => {
    useLocationStore.setState({ location: open, offer: picked });
    vi.mocked(locations.use).mockResolvedValueOnce("current");
    await state().use();
    expect(state()).toMatchObject({ busy: null, restarting: false, offer: null, error: null });
    expect(locations.current).not.toHaveBeenCalled();
  });

  it("counts every failed retry and shows the location as the Rust side read it again", async () => {
    useLocationStore.setState({ location: failed });
    vi.mocked(locations.retry).mockRejectedValueOnce("libraryMissing");
    vi.mocked(locations.current).mockResolvedValueOnce(failed);
    await state().retry();
    const locked: LibraryLocation = { ...failed, error: "libraryLocked" };
    vi.mocked(locations.retry).mockRejectedValueOnce("libraryLocked");
    vi.mocked(locations.current).mockResolvedValueOnce(locked);
    await state().retry();
    expect(state()).toMatchObject({ busy: null, failures: 2, location: locked });

    // The settings were removed meanwhile: the folder is asked for as at a first start.
    vi.mocked(locations.retry).mockRejectedValueOnce("libraryNotChosen");
    vi.mocked(locations.current).mockResolvedValueOnce(firstStart);
    await state().retry();
    expect(state()).toMatchObject({ busy: null, failures: 3, location: firstStart });

    useLocationStore.setState({ location: failed });
    await state().retry();
    expect(state()).toMatchObject({ busy: null, location: open, openedHere: true });
  });

  it("keeps the offer while another change of the library runs", async () => {
    useLocationStore.setState({ offer: picked });
    vi.mocked(locations.use).mockRejectedValueOnce("libraryBusy");
    await state().use();
    expect(state()).toMatchObject({ busy: null, error: "libraryBusy", offer: picked });
  });

  it("drops the answers of commands started before a reset", async () => {
    const choosing = pending<FolderOffer | null>();
    vi.mocked(locations.chooseFolder).mockReturnValueOnce(choosing.promise);
    const first = state().choose();
    state().reset();
    expect(state()).toMatchObject({ busy: null, offer: null, error: null });
    choosing.resolve(picked);
    await first;
    expect(state().offer).toBeNull();

    useLocationStore.setState({ location: open, offer: picked });
    const switching = pending<UseOutcome>();
    vi.mocked(locations.use).mockReturnValueOnce(switching.promise);
    const using = state().use();
    state().reset();
    switching.reject("libraryLocked");
    await using;
    expect(state()).toMatchObject({ busy: null, error: null, restarting: false, offer: null });
  });
});
