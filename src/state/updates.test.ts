// SPDX-License-Identifier: GPL-3.0-or-later
import { updatesSupported } from "../ipc/platform";
import { listenToUpdates, type UpdateInfo, updater } from "../ipc/updates";
import { deferred } from "../test-fixtures";
import { connectUpdates, storedCheckAtStart, useUpdateStore } from "./updates";

vi.mock("../ipc/updates", () => ({
  updater: { check: vi.fn(), install: vi.fn(), cancel: vi.fn(), openPage: vi.fn() },
  listenToUpdates: vi.fn(),
}));
vi.mock("../ipc/platform", () => ({ updatesSupported: vi.fn() }));

const release: UpdateInfo = { version: "0.2.0", notes: null, canInstall: true };
const store = () => useUpdateStore.getState();

/** An installation that answers when the test says so. */
function installing() {
  const answer = deferred<null>();
  vi.mocked(updater.install).mockReturnValue(answer.promise);
  useUpdateStore.setState({ release });
  store().show();
  return { answer, done: store().install() };
}

describe("updates", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    localStorage.clear();
    useUpdateStore.setState({
      checkAtStart: true,
      started: false,
      release: null,
      putOff: false,
      check: "idle",
      pageFailed: false,
      visible: false,
      phase: { step: "offer" },
      stopping: false,
      error: null,
    });
    vi.mocked(updatesSupported).mockReturnValue(true);
    vi.mocked(updater.check).mockResolvedValue(release);
    vi.mocked(updater.cancel).mockResolvedValue(null);
    vi.mocked(listenToUpdates).mockResolvedValue(() => {});
  });

  it("asks nothing where no package updates itself", async () => {
    vi.mocked(updatesSupported).mockReturnValue(false);
    await connectUpdates();
    expect(updater.check).not.toHaveBeenCalled();
  });

  it("asks once per start and follows the download", async () => {
    await connectUpdates();
    await connectUpdates();
    expect(updater.check).toHaveBeenCalledOnce();
    expect(listenToUpdates).toHaveBeenCalledTimes(2);
    expect(store().release).toEqual(release);
  });

  it("does not ask at start when that is turned off, and remembers the choice", async () => {
    expect(storedCheckAtStart()).toBe(true);
    store().setCheckAtStart(false);
    expect(localStorage.getItem("spotless.updates")).toBe("off");
    expect(storedCheckAtStart()).toBe(false);
    await store().checkOnStart();
    expect(updater.check).not.toHaveBeenCalled();
    store().setCheckAtStart(true);
    expect(storedCheckAtStart()).toBe(true);
  });

  it("says nothing when the check at start fails", async () => {
    vi.mocked(updater.check).mockRejectedValue("updateCheckFailed");
    await store().checkOnStart();
    expect(store()).toMatchObject({ release: null, check: "idle", error: null });
  });

  it("drops the answer of the start once a later check was asked for", async () => {
    const first = deferred<UpdateInfo | null>();
    vi.mocked(updater.check).mockReturnValueOnce(first.promise).mockResolvedValueOnce(null);
    const atStart = store().checkOnStart();
    await store().checkNow();
    first.resolve(release);
    await atStart;
    expect(store()).toMatchObject({ release: null, check: "upToDate" });
  });

  it("closes quietly once a cancelled download answers", async () => {
    const { answer, done } = installing();
    store().cancel();
    store().cancel();
    expect(updater.cancel).toHaveBeenCalledOnce();
    expect(store()).toMatchObject({ visible: true, stopping: true });
    // A byte count that was on its way does not undo the cancel.
    store().onProgress({ phase: "downloading", received: 10, total: 20 });
    expect(store().phase).toEqual({ step: "downloading", received: 0, total: null });
    answer.reject("updateCancelled");
    await done;
    expect(store()).toMatchObject({ visible: false, stopping: false, error: null, phase: { step: "offer" } });
  });

  it("does not report a failure that crosses the cancel", async () => {
    const { answer, done } = installing();
    store().cancel();
    answer.reject("updateDownloadFailed");
    await done;
    expect(store()).toMatchObject({ visible: false, error: null, phase: { step: "offer" } });
  });

  it("shows an installation that a cancel came too late for, and why it failed", async () => {
    const { answer, done } = installing();
    store().dismiss();
    expect(store().visible).toBe(false);
    store().onProgress({ phase: "installing", received: 0, total: null });
    expect(store()).toMatchObject({ visible: true, stopping: false, phase: { step: "installing" } });
    store().cancel();
    answer.reject("updateNotStarted");
    await done;
    expect(store()).toMatchObject({ visible: true, error: "updateNotStarted", phase: { step: "offer" } });
    expect(updater.cancel).toHaveBeenCalledOnce();
  });

  it("starts one installation at a time and ignores progress without one", async () => {
    store().onProgress({ phase: "installing", received: 0, total: null });
    expect(store()).toMatchObject({ visible: false, phase: { step: "offer" } });
    await store().install();
    expect(updater.install).not.toHaveBeenCalled();
    const { answer } = installing();
    void store().install();
    expect(updater.install).toHaveBeenCalledOnce();
    answer.resolve(null);
  });
});
