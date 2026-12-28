// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { locations } from "../../ipc/location";
import { updatesSupported } from "../../ipc/platform";
import { type UpdateInfo, updater } from "../../ipc/updates";
import { useLocationStore } from "../../state/location";
import { useUpdateStore } from "../../state/updates";
import { deferred } from "../../test-fixtures";
import { SettingsButton } from "../settings/SettingsButton";
import { UpdateDialog } from "./UpdateDialog";
import { UpdateAnnouncement, UpdateNotice } from "./UpdateNotice";

vi.mock("../../ipc/updates", () => ({
  updater: { check: vi.fn(), install: vi.fn(), cancel: vi.fn(), openPage: vi.fn() },
  listenToUpdates: vi.fn(),
}));
vi.mock("../../ipc/platform", () => ({ updatesSupported: vi.fn() }));
vi.mock("../../ipc/location", () => ({
  locations: { current: vi.fn(), suggest: vi.fn(), chooseFolder: vi.fn(), use: vi.fn(), retry: vi.fn() },
}));

const release: UpdateInfo = {
  version: "0.2.0",
  notes: "## New\n<img src=x onerror=alert(1)> **bold**",
  canInstall: true,
};
const MB = 1024 ** 2;

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const notice = () => screen.queryByRole("region", { name: "Spotless 0.2.0 is available." });
const dialog = () => screen.getByRole("dialog", { name: "Update to Spotless 0.2.0" });
const inDialog = (name: string) => within(dialog()).getByRole("button", { name });
const emit = (received: number, total: number | null) =>
  act(() => useUpdateStore.getState().onProgress({ phase: "downloading", received, total }));

function show(found: UpdateInfo | null = release) {
  useUpdateStore.setState({ release: found });
  return render(
    <main id="main" tabIndex={-1}>
      <UpdateNotice />
      <UpdateAnnouncement />
      <UpdateDialog />
    </main>,
  );
}

/** The dialog with a download that answers when the test says so. */
function download() {
  const answer = deferred<null>();
  vi.mocked(updater.install).mockReturnValue(answer.promise);
  show();
  click("Update…");
  click("Install and restart");
  return {
    fail: async (code: string) => {
      answer.reject(code);
      await flush();
    },
  };
}

beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  useLocaleStore.setState({ locale: "en" });
  useUpdateStore.setState({
    checkAtStart: true,
    started: true,
    release: null,
    putOff: false,
    check: "idle",
    pageFailed: false,
    visible: false,
    phase: { step: "offer" },
    stopping: false,
    error: null,
  });
  useLocationStore.setState({ location: null, offer: null, busy: null, error: null });
  vi.mocked(locations.current).mockResolvedValue({ state: "open", path: "D:\\Music", availableBytes: null });
  vi.mocked(updatesSupported).mockReturnValue(true);
  vi.mocked(updater.check).mockResolvedValue(release);
  vi.mocked(updater.cancel).mockResolvedValue(null);
  vi.mocked(updater.openPage).mockResolvedValue(null);
});

describe("the notice of a newer release", () => {
  it("is not there while the application is up to date", () => {
    show(null);
    expect(screen.queryByRole("region")).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  it("is announced without taking the focus, and Later puts it off", () => {
    show(null);
    const announcement = screen.getByRole("status");
    act(() => useUpdateStore.setState({ release }));
    expect(announcement).toHaveTextContent("Spotless 0.2.0 is available.");
    expect(document.activeElement).toBe(document.body);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(within(notice()!).getByRole("button", { name: "Update…" })).toHaveAttribute("aria-haspopup", "dialog");

    screen.getByRole("button", { name: "Later" }).focus();
    click("Later");
    expect(notice()).not.toBeInTheDocument();
    expect(announcement).toBeEmptyDOMElement();
    expect(document.activeElement).toBe(screen.getByRole("main"));
  });

  it("only shows the page of the release for a copy that cannot install it", async () => {
    show({ ...release, canInstall: false });
    expect(screen.queryByRole("button", { name: "Update…" })).not.toBeInTheDocument();
    click("Open release page");
    await flush();
    expect(updater.openPage).toHaveBeenCalledOnce();
    expect(updater.install).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    vi.mocked(updater.openPage).mockRejectedValueOnce("updateCheckFailed");
    click("Open release page");
    await flush();
    expect(screen.getByRole("alert")).toHaveTextContent("The release page could not be opened.");
  });
});

describe("the update dialog", () => {
  it("shows the notes as text and installs only on request", () => {
    show();
    click("Update…");
    const notes = within(dialog()).getByRole("region", { name: "Release notes" });
    expect(notes.textContent).toBe(release.notes);
    expect(notes.children).toHaveLength(0);
    expect(notes).toHaveAttribute("tabindex", "0");
    const install = inDialog("Install and restart");
    expect(install).toHaveAccessibleDescription(
      "Your library, settings and listening place are kept. Spotless closes, installs the update and starts again.",
    );
    expect(document.activeElement).toBe(install);
    expect(updater.install).not.toHaveBeenCalled();
    expect(within(dialog()).queryByRole("progressbar")).not.toBeInTheDocument();

    fireEvent.click(inDialog("Cancel"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(updater.cancel).not.toHaveBeenCalled();
    expect(notice()).toBeInTheDocument();
  });

  it("leaves out the box of the notes where the release has none", () => {
    show({ ...release, notes: null });
    click("Update…");
    expect(within(dialog()).queryByRole("region")).not.toBeInTheDocument();
  });

  it("follows the download and the installation, and announces each step once", () => {
    download();
    expect(updater.install).toHaveBeenCalledOnce();
    const said = within(dialog()).getByRole("status");
    const bar = () => within(dialog()).getByRole("progressbar");
    expect(said).toHaveTextContent("Downloading…");
    expect(bar()).not.toHaveAttribute("aria-valuenow");
    expect(inDialog("Install and restart")).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(inDialog("Install and restart"));
    expect(updater.install).toHaveBeenCalledOnce();

    emit(2 * MB, 4 * MB);
    expect(bar()).toHaveAttribute("aria-valuetext", "Downloading… 2 MB of 4 MB");
    expect(bar()).toHaveAttribute("aria-valuenow", String(2 * MB));
    expect(dialog()).toHaveTextContent("Downloading… 2 MB of 4 MB");
    expect(said.textContent).toBe("Downloading…");
    emit(3 * MB, null);
    expect(dialog()).toHaveTextContent("Downloading… 3 MB");
    expect(bar()).not.toHaveAttribute("aria-valuenow");

    act(() => useUpdateStore.getState().onProgress({ phase: "installing", received: 0, total: null }));
    expect(said.textContent).toBe("Installing…");
    expect(bar()).toHaveAccessibleName("Installing…");
    expect(inDialog("Cancel")).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(inDialog("Cancel"));
    expect(updater.cancel).not.toHaveBeenCalled();
    expect(dialog()).toBeInTheDocument();
  });

  it.each([
    ["updateDownloadFailed", "The update could not be downloaded. Nothing was changed."],
    ["updateRefused", "The downloaded file is not the one the project published, so it was not installed."],
    ["updateNotStarted", "The installer could not be started."],
    ["updateOtherWindow", "Another Spotless window is open. Close it and try again."],
    ["importRunning", "Finish or cancel the import first."],
    ["toolsBusy", "Wait until ffmpeg is installed."],
    ["updateBusy", "An update is already being downloaded."],
    ["invalidInput", "Something went wrong. Try again."],
  ])("explains %s and can be asked again", async (code, message) => {
    const { fail } = download();
    await fail(code);
    expect(within(dialog()).getByRole("alert").textContent).toBe(message);
    expect(within(dialog()).queryByRole("progressbar")).not.toBeInTheDocument();
    expect(inDialog("Install and restart")).toHaveAttribute("aria-disabled", "false");

    fireEvent.click(inDialog("Cancel"));
    click("Update…");
    expect(within(dialog()).queryByRole("alert")).not.toBeInTheDocument();
  });

  it("cancels the download and closes without a message", async () => {
    const { fail } = download();
    fireEvent.click(inDialog("Cancel"));
    expect(updater.cancel).toHaveBeenCalledOnce();
    expect(within(dialog()).getByRole("status")).toHaveTextContent("Cancelling…");
    expect(inDialog("Cancel")).toHaveAttribute("aria-disabled", "true");
    await fail("updateCancelled");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(notice()).toBeInTheDocument();
  });

  it("cancels the download on Escape", async () => {
    const { fail } = download();
    fireEvent(dialog(), new Event("cancel", { cancelable: true }));
    expect(updater.cancel).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await fail("updateCancelled");
    click("Update…");
    expect(inDialog("Install and restart")).toHaveAttribute("aria-disabled", "false");
    expect(within(dialog()).queryByRole("progressbar")).not.toBeInTheDocument();
  });
});

describe("updates in the settings", () => {
  async function openSettings() {
    render(
      <>
        <SettingsButton />
        <UpdateDialog />
      </>,
    );
    click("Settings");
    await flush();
    return within(screen.getByRole("dialog", { name: "Settings" })).getByRole("region", { name: "Updates" });
  }

  it("has no section where no package updates itself", async () => {
    vi.mocked(updatesSupported).mockReturnValue(false);
    render(<SettingsButton />);
    click("Settings");
    await flush();
    const settings = screen.getByRole("dialog", { name: "Settings" });
    expect(within(settings).queryByRole("region", { name: "Updates" })).not.toBeInTheDocument();
  });

  it("keeps whether to check at start", async () => {
    const section = await openSettings();
    const atStart = within(section).getByRole("switch", { name: "Check for updates when Spotless starts" });
    expect(atStart).toBeChecked();
    fireEvent.click(atStart);
    expect(atStart).not.toBeChecked();
    expect(localStorage.getItem("spotless.updates")).toBe("off");
    fireEvent.click(atStart);
    expect(localStorage.getItem("spotless.updates")).toBe("on");
  });

  it("checks on request and says that nothing is newer", async () => {
    const answer = deferred<UpdateInfo | null>();
    vi.mocked(updater.check).mockReturnValue(answer.promise);
    const section = await openSettings();
    const check = within(section).getByRole("button", { name: "Check now" });
    fireEvent.click(check);
    expect(within(section).getByRole("status")).toHaveTextContent("Checking for updates…");
    expect(check).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(check);
    expect(updater.check).toHaveBeenCalledOnce();
    answer.resolve(null);
    await flush();
    expect(within(section).getByRole("status")).toHaveTextContent("Spotless is up to date.");
    expect(check).toHaveAttribute("aria-disabled", "false");
  });

  it("says that the check failed, and forgets it when it opens again", async () => {
    vi.mocked(updater.check).mockRejectedValue("updateCheckFailed");
    const section = await openSettings();
    fireEvent.click(within(section).getByRole("button", { name: "Check now" }));
    await flush();
    expect(within(section).getByRole("alert")).toHaveTextContent("Could not check for updates.");
    expect(within(section).getByRole("status")).toBeEmptyDOMElement();

    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Close" }));
    click("Settings");
    await flush();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("offers the release it finds, also one the notice put off", async () => {
    useUpdateStore.setState({ putOff: true });
    const section = await openSettings();
    fireEvent.click(within(section).getByRole("button", { name: "Check now" }));
    await flush();
    expect(within(section).getByRole("status")).toHaveTextContent("Spotless 0.2.0 is available.");
    fireEvent.click(within(section).getByRole("button", { name: "Update…" }));
    expect(inDialog("Install and restart")).toBeInTheDocument();
    fireEvent.click(inDialog("Cancel"));
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  });

  it("shows the page of the release for a copy that cannot install it", async () => {
    useUpdateStore.setState({ release: { ...release, canInstall: false } });
    const section = await openSettings();
    fireEvent.click(within(section).getByRole("button", { name: "Open release page" }));
    await flush();
    expect(updater.openPage).toHaveBeenCalledOnce();
  });
});
