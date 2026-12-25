// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { applyTheme, useThemeStore } from "../../app/theme";
import { useLocaleStore } from "../../i18n";
import { importer, type ScanPreview } from "../../ipc/import";
import { type FolderOffer, type LibraryLocation, locations, type UseOutcome } from "../../ipc/location";
import { openLogFolder } from "../../ipc/log";
import { useImportStore } from "../../state/import";
import { useLocationStore } from "../../state/location";
import { useToolsStore } from "../../state/tools";
import { ImportButton } from "../import/ImportButton";
import { ImportDialog } from "../import/ImportDialog";
import { SettingsButton } from "./SettingsButton";

vi.mock("../../ipc/location", () => ({
  locations: { current: vi.fn(), suggest: vi.fn(), chooseFolder: vi.fn(), use: vi.fn(), retry: vi.fn() },
}));
vi.mock("../../ipc/import", async (original) => ({
  ...(await original<typeof import("../../ipc/import")>()),
  importer: { chooseFolder: vi.fn(), scan: vi.fn(), start: vi.fn(), cancel: vi.fn() },
  listenToImport: vi.fn(),
}));

vi.mock("../../ipc/log", () => ({ openLogFolder: vi.fn() }));

const open: LibraryLocation = { state: "open", path: "D:\\Music\\Spotless", availableBytes: 500 * 1024 ** 3 };
const picked: FolderOffer = {
  id: 3,
  path: "E:\\Archive\\Spotless",
  existing: false,
  availableBytes: 1024 ** 3,
  lowSpace: true,
};
const preview: ScanPreview = {
  audioFiles: 2,
  audioBytes: 2_000_000,
  formats: [{ container: "flac", files: 2 }],
  notAudio: 0,
  links: 0,
  tooLarge: 0,
  notFiles: 0,
  unreadable: [],
  truncated: false,
};

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const button = (name: string) => screen.getByRole("button", { name });
const library = () => within(screen.getByRole("dialog", { name: "Settings" })).getByRole("region", { name: "Library" });

/** A command that answers when the test says so. */
function pending<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return {
    promise,
    resolve: async (value: T) => {
      resolve(value);
      await flush();
    },
    reject: async (reason: unknown) => {
      reject(reason);
      await flush();
    },
  };
}

async function openSettings() {
  fireEvent.click(button("Settings"));
  await flush();
  return screen.getByRole("dialog", { name: "Settings" });
}

async function toConfirmation() {
  render(<SettingsButton />);
  await openSettings();
  fireEvent.click(button("Use another folder…"));
  await flush();
  return within(library()).getByRole("region", { name: "New library folder" });
}

describe("settings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useLocaleStore.setState({ locale: "en" });
    useLocationStore.setState({
      location: { ...open, availableBytes: null },
      loadError: null,
      offer: null,
      busy: null,
      error: null,
      failures: 0,
      restarting: false,
      openedHere: false,
    });
    useImportStore.setState({
      visible: false,
      phase: { step: "intro" },
      storage: "original",
      defaultStorage: "original",
      error: null,
    });
    useToolsStore.setState({ state: "ready", offer: null, visible: false, phase: { step: "offer" }, error: null });
    vi.mocked(locations.current).mockResolvedValue(open);
    vi.mocked(locations.chooseFolder).mockResolvedValue(picked);
    vi.mocked(locations.use).mockReturnValue(new Promise(() => {}));
    vi.mocked(importer.chooseFolder).mockResolvedValue({ id: 9, name: "Records" });
    vi.mocked(importer.scan).mockResolvedValue(preview);
    vi.mocked(importer.start).mockResolvedValue(null);
  });

  afterEach(() => {
    useThemeStore.getState().setTheme("system");
    applyTheme("system");
    localStorage.clear();
  });

  it("opens from the gear, changes the theme and gives the focus back on Escape", async () => {
    render(<SettingsButton />);
    const gear = button("Settings");
    expect(gear).toHaveAttribute("title", "Settings");
    expect(gear).toHaveAttribute("aria-haspopup", "dialog");
    const dialog = await openSettings();
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Close" }));
    const theme = within(dialog).getByRole("combobox", { name: "Theme" });
    expect(within(theme).getAllByRole("option").map((option) => option.textContent)).toEqual(["System", "Light", "Dark"]);
    fireEvent.change(theme, { target: { value: "dark" } });
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(localStorage.getItem("spotless.theme")).toBe("dark");

    fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(document.activeElement).toBe(gear);
  });

  it("shows the folder of the open library with its free space as it is now", async () => {
    render(<SettingsButton />);
    await openSettings();
    expect(locations.current).toHaveBeenCalledOnce();
    expect(library()).toHaveTextContent(open.path);
    expect(library()).toHaveTextContent("500 GB free");
  });

  it("confirms a switch before it restarts into the new folder", async () => {
    const confirmation = await toConfirmation();
    expect(document.activeElement).toBe(confirmation);
    expect(confirmation).toHaveTextContent(picked.path);
    expect(confirmation).toHaveTextContent("1 GB free");
    expect(confirmation).toHaveTextContent("Less than 2 GB is free on this drive.");
    expect(confirmation).toHaveAccessibleDescription(
      "Spotless will restart and open the library in this folder. The current library stays where it is; nothing is moved or deleted. An import that is running stops.",
    );
    expect(locations.use).not.toHaveBeenCalled();

    fireEvent.click(button("Restart and open"));
    expect(locations.use).toHaveBeenCalledWith(3);
    expect(within(library()).getByRole("status")).toHaveTextContent("Restarting Spotless…");
    expect(confirmation).toHaveAttribute("aria-busy", "true");
    for (const name of ["Restart and open", "Cancel"]) {
      expect(within(confirmation).getByRole("button", { name })).toHaveAttribute("aria-disabled", "true");
    }
    fireEvent.click(button("Restart and open"));
    expect(locations.use).toHaveBeenCalledOnce();
  });

  it("leaves everything as it is on Cancel", async () => {
    await toConfirmation();
    fireEvent.click(within(library()).getByRole("button", { name: "Cancel" }));
    expect(within(library()).queryByRole("region", { name: "New library folder" })).not.toBeInTheDocument();
    expect(document.activeElement).toBe(button("Use another folder…"));
    expect(locations.use).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
  });

  it("forgets the folder when the settings close and open again", async () => {
    await toConfirmation();
    fireEvent.click(within(screen.getByRole("dialog")).getAllByRole("button", { name: "Close" })[0]!);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await openSettings();
    expect(within(library()).queryByRole("region", { name: "New library folder" })).not.toBeInTheDocument();
    expect(locations.use).not.toHaveBeenCalled();
  });

  it("shows nothing new when the folder dialog is closed", async () => {
    vi.mocked(locations.chooseFolder).mockResolvedValueOnce(null);
    render(<SettingsButton />);
    await openSettings();
    fireEvent.click(button("Use another folder…"));
    expect(within(library()).getByRole("status")).toHaveTextContent("Choose a folder in the window that opened.");
    expect(button("Use another folder…")).toHaveAttribute("aria-disabled", "true");
    await flush();
    expect(within(library()).queryByRole("region", { name: "New library folder" })).not.toBeInTheDocument();
    expect(within(library()).getByRole("status")).toHaveTextContent("");
  });

  it("explains a refused folder and a switch that failed", async () => {
    vi.mocked(locations.chooseFolder).mockRejectedValueOnce("networkFolder");
    render(<SettingsButton />);
    await openSettings();
    fireEvent.click(button("Use another folder…"));
    await flush();
    expect(within(library()).getByRole("alert")).toHaveTextContent("The library cannot be on a network drive");

    fireEvent.click(button("Use another folder…"));
    await flush();
    const switching = pending<UseOutcome>();
    vi.mocked(locations.use).mockReturnValueOnce(switching.promise);
    fireEvent.click(button("Restart and open"));
    await switching.reject("libraryLocked");
    expect(within(library()).getByRole("alert")).toHaveTextContent("The library is open in another Spotless window.");
    expect(within(library()).getByRole("status")).toHaveTextContent("");
    expect(button("Restart and open")).toHaveAttribute("aria-disabled", "false");
  });

  it("keeps a switch that runs when the settings close, and shows its failure on the next opening", async () => {
    const confirmation = await toConfirmation();
    const switching = pending<UseOutcome>();
    vi.mocked(locations.use).mockReturnValueOnce(switching.promise);
    fireEvent.click(within(confirmation).getByRole("button", { name: "Restart and open" }));
    // A repeated Escape cannot be refused by the page.
    fireEvent(screen.getByRole("dialog", { name: "Settings" }), new Event("cancel", { cancelable: false }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await switching.reject("libraryLocked");

    await openSettings();
    expect(within(library()).getByRole("alert")).toHaveTextContent("The library is open in another Spotless window.");
    expect(within(library()).getByRole("region", { name: "New library folder" })).toHaveTextContent(picked.path);

    // Closed again without a switch running, the folder and the failure are forgotten.
    fireEvent.click(within(screen.getByRole("dialog")).getAllByRole("button", { name: "Close" })[0]!);
    await openSettings();
    expect(within(library()).queryByRole("alert")).not.toBeInTheDocument();
    expect(within(library()).queryByRole("region", { name: "New library folder" })).not.toBeInTheDocument();
  });

  it("does not offer a restart into the library that is open", async () => {
    vi.mocked(locations.chooseFolder).mockResolvedValueOnce({ ...picked, path: open.path, existing: true, lowSpace: false });
    const confirmation = await toConfirmation();
    expect(confirmation).toHaveTextContent("A library is already in this folder.");
    expect(confirmation).toHaveAccessibleDescription("The library in this folder is the one open now.");
    expect(within(confirmation).queryByRole("button", { name: "Restart and open" })).not.toBeInTheDocument();
  });

  it("keeps the storage format for new imports and starts every import with it", async () => {
    render(
      <>
        <SettingsButton />
        <ImportButton compact={false} />
        <ImportDialog />
      </>,
    );
    const dialog = await openSettings();
    const group = within(dialog).getByRole("group", { name: "How to keep the audio" });
    expect(group).toHaveAccessibleDescription(
      "Every import starts with this choice, and you can change it for that import.",
    );
    expect(within(group).getByRole("radio", { name: /Keep the original/ })).toBeChecked();
    fireEvent.click(within(group).getByRole("radio", { name: /Convert to MP3/ }));
    expect(group).toHaveTextContent("MP3 discards part of the sound.");
    expect(localStorage.getItem("spotless.storage")).toBe("mp3");
    fireEvent(dialog, new Event("cancel", { cancelable: true }));

    fireEvent.click(button("Import a folder"));
    fireEvent.click(button("Choose folder"));
    await flush();
    const importing = screen.getByRole("dialog", { name: "Import a folder" });
    expect(within(importing).getByRole("radio", { name: /Convert to MP3/ })).toBeChecked();
    // A choice for one import leaves the default as it is.
    fireEvent.click(within(importing).getByRole("radio", { name: /Keep the original/ }));
    fireEvent.click(within(importing).getByRole("button", { name: "Start import" }));
    await flush();
    expect(importer.start).toHaveBeenCalledWith(9, "original", false);
    act(() =>
      useImportStore.getState().onFinished({
        progress: { total: 2, done: 2, imported: 2, duplicates: 0, refused: 0, failed: 0, updated: 0 },
        refused: [],
        failed: [],
        converted: [],
        stopped: null,
        playlist: null,
      }),
    );
    fireEvent.click(button("Done"));
    expect(localStorage.getItem("spotless.storage")).toBe("mp3");

    fireEvent.click(button("Import a folder"));
    fireEvent.click(button("Choose folder"));
    await flush();
    expect(within(screen.getByRole("dialog")).getByRole("radio", { name: /Convert to MP3/ })).toBeChecked();
  });

  it("opens the folder of the log and says when that fails", async () => {
    vi.mocked(openLogFolder).mockRejectedValueOnce("logUnavailable").mockResolvedValueOnce(null);
    render(<SettingsButton />);
    await openSettings();
    const section = screen.getByRole("region", { name: "Troubleshooting" });
    const show = within(section).getByRole("button", { name: "Open the log folder" });
    expect(show).toHaveAccessibleDescription(/no names of files, folders or tracks/);
    fireEvent.click(show);
    await flush();
    expect(within(section).getByRole("alert")).toHaveTextContent("The folder of the log could not be opened.");
    fireEvent.click(show);
    await flush();
    expect(within(section).queryByRole("alert")).not.toBeInTheDocument();
    expect(openLogFolder).toHaveBeenCalledTimes(2);
  });
});
