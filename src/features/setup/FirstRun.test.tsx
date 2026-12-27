// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { translate, useLocaleStore } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import { type FolderOffer, type LibraryLocation, locations, type UseOutcome } from "../../ipc/location";
import { updatesSupported } from "../../ipc/platform";
import { useLocationStore } from "../../state/location";
import { FirstRun } from "./FirstRun";

vi.mock("../../ipc/location", () => ({
  locations: { current: vi.fn(), suggest: vi.fn(), chooseFolder: vi.fn(), use: vi.fn(), retry: vi.fn() },
}));
vi.mock("../../ipc/platform", () => ({ updatesSupported: vi.fn() }));

const suggested: FolderOffer = {
  id: 1,
  path: "C:\\Users\\me\\AppData\\Local\\Spotless\\library",
  existing: false,
  availableBytes: 120 * 1024 ** 3,
  lowSpace: false,
};
const picked: FolderOffer = {
  id: 2,
  path: "D:\\A folder with a rather long name\\and another one below it\\Spotless",
  existing: true,
  availableBytes: 1.5 * 1024 ** 3,
  lowSpace: true,
};
const failed: LibraryLocation = { state: "failed", path: "E:\\Music\\Spotless", error: "libraryMissing" };

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const button = (name: string) => screen.getByRole("button", { name });
const card = () => screen.getByRole("main");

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

async function show(location: LibraryLocation) {
  useLocationStore.setState({ location });
  render(<FirstRun />);
  await flush();
}

describe("first-run screen", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(updatesSupported).mockReturnValue(true);
    useLocaleStore.setState({ locale: "en" });
    useLocationStore.setState({
      location: null,
      loadError: null,
      offer: null,
      busy: null,
      error: null,
      failures: 0,
      restarting: false,
      openedHere: false,
    });
    vi.mocked(locations.current).mockResolvedValue({ state: "notChosen", settingsLost: false });
    vi.mocked(locations.suggest).mockResolvedValue(suggested);
    vi.mocked(locations.chooseFolder).mockResolvedValue(picked);
    vi.mocked(locations.use).mockResolvedValue("opened");
    vi.mocked(locations.retry).mockResolvedValue(null);
  });

  it("speaks of releases only where they are looked for", async () => {
    vi.mocked(updatesSupported).mockReturnValue(false);
    await show({ state: "notChosen", settingsLost: false });
    expect(card()).toHaveTextContent("The one exception is FFmpeg");
    expect(card()).not.toHaveTextContent("newer release");
  });

  it("welcomes with what Spotless does and the folder it suggests", async () => {
    await show({ state: "notChosen", settingsLost: false });
    const heading = screen.getByRole("heading", { level: 1, name: "Welcome to Spotless" });
    expect(document.activeElement).toBe(heading);
    expect(card()).toHaveAccessibleName("Welcome to Spotless");
    expect(card()).toHaveTextContent("It does not download, upload or share music, and it sends nothing about you anywhere.");
    expect(card()).toHaveTextContent("ask for a newer release when it starts, which you can turn off in Settings");
    expect(card()).toHaveTextContent("Use Spotless only for files you have the right to use. It comes as is, without any warranty.");
    const folder = screen.getByRole("region", { name: "Library folder" });
    expect(folder).toHaveTextContent(suggested.path);
    expect(folder).toHaveTextContent("120 GB free");
    expect(folder).toHaveTextContent("Music libraries grow large.");
    expect(folder).not.toHaveTextContent("A library is already in this folder");
    expect(locations.suggest).toHaveBeenCalledOnce();
    expect(button("Choose another folder…")).toBeInTheDocument();
    expect(button("Start")).toHaveClass("button--primary");
  });

  it("points out a library that is there already and a drive with little space", async () => {
    vi.mocked(locations.suggest).mockResolvedValue(picked);
    await show({ state: "notChosen", settingsLost: false });
    const folder = screen.getByRole("region", { name: "Library folder" });
    expect(folder).toHaveTextContent(picked.path);
    expect(folder).toHaveTextContent("1.5 GB free");
    expect(folder).toHaveTextContent("A library is already in this folder. Spotless opens it as it is.");
    expect(folder).toHaveTextContent("Less than 2 GB is free on this drive.");
    expect(button("Open library")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start" })).not.toBeInTheDocument();
  });

  it("keeps the folder when the system dialog is closed and shows a picked one", async () => {
    await show({ state: "notChosen", settingsLost: false });
    const choosing = pending<FolderOffer | null>();
    vi.mocked(locations.chooseFolder).mockReturnValueOnce(choosing.promise);
    fireEvent.click(button("Choose another folder…"));
    expect(screen.getByRole("status")).toHaveTextContent("Choose a folder in the window that opened.");
    expect(screen.getByRole("region", { name: "Library folder" })).toHaveAttribute("aria-busy", "true");
    expect(card()).not.toHaveAttribute("aria-busy");
    for (const name of ["Choose another folder…", "Start"]) {
      expect(button(name)).toHaveAttribute("aria-disabled", "true");
    }
    fireEvent.click(button("Start"));
    expect(locations.use).not.toHaveBeenCalled();
    await choosing.resolve(null);
    expect(screen.getByRole("region", { name: "Library folder" })).toHaveTextContent(suggested.path);
    expect(screen.getByRole("status")).toHaveTextContent("");
    expect(screen.getByRole("region", { name: "Library folder" })).toHaveAttribute("aria-busy", "false");

    fireEvent.click(button("Choose another folder…"));
    await flush();
    expect(screen.getByRole("region", { name: "Library folder" })).toHaveTextContent(picked.path);
    fireEvent.click(button("Open library"));
    expect(locations.use).toHaveBeenCalledWith(2);
    await flush();
  });

  it("says that it creates the library and waits for it", async () => {
    await show({ state: "notChosen", settingsLost: false });
    const using = pending<UseOutcome>();
    vi.mocked(locations.use).mockReturnValueOnce(using.promise);
    fireEvent.click(button("Start"));
    expect(screen.getByRole("status")).toHaveTextContent("Creating the library…");
    expect(button("Start")).toHaveAttribute("aria-disabled", "true");
    expect(button("Choose another folder…")).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(button("Start"));
    fireEvent.click(button("Choose another folder…"));
    expect(locations.use).toHaveBeenCalledOnce();
    expect(locations.chooseFolder).not.toHaveBeenCalled();
    await using.resolve("opened");
    expect(locations.current).toHaveBeenCalledOnce();
  });

  it.each(["networkFolder", "folderTaken", "folderUnavailable"] as const)(
    "explains a folder refused as %s next to the buttons",
    async (code) => {
      await show({ state: "notChosen", settingsLost: false });
      vi.mocked(locations.chooseFolder).mockRejectedValueOnce(code);
      fireEvent.click(button("Choose another folder…"));
      await flush();
      expect(screen.getByRole("alert")).toHaveTextContent(translate("en", ERROR_MESSAGE[code]));
      expect(screen.getByRole("region", { name: "Library folder" })).toHaveTextContent(suggested.path);
      expect(button("Start")).toHaveAttribute("aria-disabled", "false");
    },
  );

  it.each(["folderTaken", "libraryLocked", "libraryMissing", "libraryDamaged", "storageFailed"] as const)(
    "keeps the folder and explains %s when the library cannot go there",
    async (code) => {
      await show({ state: "notChosen", settingsLost: false });
      vi.mocked(locations.use).mockRejectedValueOnce(code);
      fireEvent.click(button("Start"));
      await flush();
      expect(screen.getByRole("alert")).toHaveTextContent(translate("en", ERROR_MESSAGE[code]));
      expect(button("Start")).toHaveAttribute("aria-disabled", "false");
      expect(locations.current).not.toHaveBeenCalled();
    },
  );

  it("asks for a folder again when the offer was lost", async () => {
    await show({ state: "notChosen", settingsLost: false });
    vi.mocked(locations.use).mockRejectedValueOnce("invalidInput");
    fireEvent.click(button("Start"));
    await flush();
    expect(screen.getByRole("alert")).toHaveTextContent("Spotless lost track of this folder. Choose it again.");
    expect(screen.queryByRole("button", { name: "Start" })).not.toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Library folder" })).toHaveTextContent("No folder is chosen yet.");
    expect(button("Choose a folder…")).toHaveClass("button--primary");
  });

  it("says when no folder could be suggested", async () => {
    vi.mocked(locations.suggest).mockRejectedValueOnce("libraryUnavailable");
    await show({ state: "notChosen", settingsLost: false });
    expect(screen.getByRole("alert")).toHaveTextContent("The library could not be opened.");
    expect(button("Choose a folder…")).toBeInTheDocument();
  });

  it("asks where the library is when the settings could not be read", async () => {
    await show({ state: "notChosen", settingsLost: true });
    expect(screen.getByRole("heading", { level: 1, name: "Where is your library?" })).toBeInTheDocument();
    expect(card()).toHaveTextContent("Choose the folder of your library to open it as it is");
    expect(card()).not.toHaveTextContent("Welcome");
    expect(card()).not.toHaveTextContent("without any warranty");
    expect(screen.getByRole("region", { name: "Library folder" })).toHaveTextContent(suggested.path);
  });

  it("explains a library that did not open and announces every failed retry", async () => {
    await show(failed);
    expect(screen.getByRole("heading", { level: 1, name: "The library did not open" })).toBeInTheDocument();
    expect(locations.suggest).not.toHaveBeenCalled();
    expect(card()).not.toHaveTextContent("Welcome");
    const recorded = screen.getByRole("region", { name: "Library folder" });
    expect(recorded).toHaveTextContent(failed.path!);
    expect(recorded).toHaveTextContent("There is no library in its folder any more.");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(button("Try again")).toHaveClass("button--primary");

    // A failed retry reads the location again; the Rust side has the new reason by then.
    vi.mocked(locations.current).mockResolvedValue({ ...failed, error: "libraryLocked" });
    vi.mocked(locations.retry).mockRejectedValueOnce("libraryLocked");
    fireEvent.click(button("Try again"));
    expect(screen.getByRole("status")).toHaveTextContent("Opening the library…");
    expect(recorded).toHaveAttribute("aria-busy", "true");
    await flush();
    expect(screen.getByRole("alert")).toHaveTextContent("The library is open in another Spotless window.");

    vi.mocked(locations.retry).mockRejectedValueOnce("libraryLocked");
    const first = screen.getByRole("alert");
    fireEvent.click(button("Try again"));
    await flush();
    expect(screen.getByRole("alert")).not.toBe(first);
    expect(locations.retry).toHaveBeenCalledTimes(2);
  });

  it("suggests a folder when a retry finds no location recorded any more", async () => {
    await show(failed);
    vi.mocked(locations.retry).mockRejectedValueOnce("libraryNotChosen");
    vi.mocked(locations.current).mockResolvedValueOnce({ state: "notChosen", settingsLost: false });
    fireEvent.click(button("Try again"));
    await flush();
    expect(screen.getByRole("heading", { level: 1, name: "Welcome to Spotless" })).toBeInTheDocument();
    expect(locations.suggest).toHaveBeenCalledOnce();
    expect(screen.getByRole("region", { name: "Library folder" })).toHaveTextContent(suggested.path);
  });

  it("offers another folder for a library that did not open", async () => {
    await show(failed);
    fireEvent.click(button("Choose another folder…"));
    await flush();
    const chosen = screen.getByRole("region", { name: "Chosen folder" });
    expect(chosen).toHaveTextContent(picked.path);
    expect(within(screen.getByRole("region", { name: "Library folder" })).getByText(failed.path!)).toBeInTheDocument();
    expect(button("Try again")).not.toHaveClass("button--primary");
    fireEvent.click(button("Open library"));
    expect(locations.use).toHaveBeenCalledWith(2);
    await flush();
  });

  it("explains a location that could not be read and asks again", async () => {
    useLocationStore.setState({ loadError: "playerUnavailable" });
    render(<FirstRun />);
    expect(screen.getByRole("heading", { level: 1, name: "Spotless could not start" })).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Something went wrong. Try again.");
    expect(locations.suggest).not.toHaveBeenCalled();
    fireEvent.click(button("Try again"));
    await flush();
    expect(locations.current).toHaveBeenCalledOnce();
  });
});
