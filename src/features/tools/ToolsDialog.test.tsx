// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { translate, useLocaleStore } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import { installer, type ToolsOffer, type ToolsProgress } from "../../ipc/tools";
import { useImportStore } from "../../state/import";
import { useToolsStore } from "../../state/tools";
import { ImportButton } from "../import/ImportButton";
import { ImportDialog } from "../import/ImportDialog";
import { ToolsDialog } from "./ToolsDialog";

vi.mock("../../ipc/tools", () => ({
  installer: { status: vi.fn(), download: vi.fn(), pickArchive: vi.fn(), cancel: vi.fn() },
  listenToTools: vi.fn(),
}));
vi.mock("../../ipc/import", async (original) => ({
  ...(await original<typeof import("../../ipc/import")>()),
  importer: { chooseFolder: vi.fn(), scan: vi.fn(), start: vi.fn(), cancel: vi.fn() },
  listenToImport: vi.fn(),
}));

const offer: ToolsOffer = {
  source: "github.com/FFmpeg-Builds/FFmpeg-Builds",
  url: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/a/ffmpeg.zip",
  downloadBytes: 82_792_900,
  installedBytes: 162_183_651,
  license: "LGPL-3.0-or-later",
};
const half: ToolsProgress = { phase: "downloading", received: offer.downloadBytes / 2, total: offer.downloadBytes };
const installing: ToolsProgress = { phase: "installing", received: 0, total: offer.downloadBytes };

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const emit = (progress: ToolsProgress) => act(() => useToolsStore.getState().onProgress(progress));
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const statuses = () => screen.queryAllByRole("status").map((region) => region.textContent).filter(Boolean);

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

function openWindow() {
  render(
    <>
      <ImportButton compact={false} />
      <ToolsDialog />
      <ImportDialog />
    </>,
  );
  click("Import a folder");
  return screen.getByRole("dialog", { name: "Import needs FFmpeg" });
}

function startDownload() {
  const download = pending<null>();
  vi.mocked(installer.download).mockReturnValue(download.promise);
  openWindow();
  click("Download");
  return download;
}

const dismissed = () => localStorage.getItem("spotless.toolsOffer") === "dismissed";

describe("ffmpeg window", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useLocaleStore.setState({ locale: "en" });
    useToolsStore.setState({
      state: "missing",
      offer,
      visible: false,
      phase: { step: "offer" },
      stopping: false,
      error: null,
    });
    useImportStore.setState({ visible: false, phase: { step: "intro" }, error: null });
    vi.mocked(installer.cancel).mockResolvedValue(null);
  });

  it("says what is fetched, from where and at what cost before anything is sent", () => {
    const window = openWindow();
    expect(window).toHaveTextContent("They are not part of the installer");
    expect(window).toHaveTextContent("Sourcegithub.com/FFmpeg-Builds/FFmpeg-Builds");
    expect(window).toHaveTextContent("Download size79 MB");
    expect(window).toHaveTextContent("Size on disk154.7 MB");
    expect(window).toHaveTextContent("LicenseLGPL-3.0-or-later");
    expect(window).toHaveTextContent("GitHub will see your IP address. Nothing else about you is sent.");
    expect(document.activeElement).toHaveTextContent("Download");
    expect(installer.download).not.toHaveBeenCalled();
  });

  it("gives the exact archive as text to copy, not as a link", () => {
    const window = openWindow();
    const address = within(window).getByRole("textbox", { name: "Address of the archive" });
    expect(address).toHaveValue(offer.url);
    expect(address).toHaveAttribute("readonly");
    expect(address).toHaveAccessibleDescription(/Only this exact archive is accepted/);
    expect(within(window).queryByRole("link")).not.toBeInTheDocument();
    expect(window.querySelector("details")).not.toHaveAttribute("open");
  });

  it("warns after Not now, goes back on request and remembers the answer", () => {
    openWindow();
    click("Not now");
    const warning = screen.getByRole("dialog", { name: "No music can be added yet" });
    expect(warning).toHaveTextContent("Without FFmpeg, Spotless cannot import anything.");
    expect(warning).toHaveTextContent("download it later with the import button");
    expect(document.activeElement).toHaveTextContent("Close");
    expect(dismissed()).toBe(true);
    click("Back");
    expect(screen.getByRole("dialog", { name: "Import needs FFmpeg" })).toBeInTheDocument();
    click("Not now");
    fireEvent.click(within(screen.getByRole("dialog")).getAllByRole("button", { name: "Close" }).at(-1)!);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    click("Import a folder");
    expect(screen.getByRole("dialog", { name: "Import needs FFmpeg" })).toBeInTheDocument();
  });

  it.each(["Escape", "the close button"])("remembers a dismissal by %s", (way) => {
    const window = openWindow();
    if (way === "Escape") fireEvent(window, new Event("cancel", { cancelable: true }));
    else click("Close");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(dismissed()).toBe(true);
  });

  it("follows the download and the installation and leads on to the import", async () => {
    const download = startDownload();
    const bar = screen.getByRole("progressbar", { name: "Downloading FFmpeg" });
    expect(bar).toHaveAttribute("aria-valuenow", "0");
    expect(statuses()).toEqual(["Downloading FFmpeg"]);

    emit(half);
    expect(bar).toHaveAttribute("aria-valuemax", String(offer.downloadBytes));
    expect(bar).toHaveAttribute("aria-valuenow", String(offer.downloadBytes / 2));
    expect(bar).toHaveAttribute("aria-valuetext", "39.5 MB of 79 MB");
    expect(statuses()).toEqual(["Downloading FFmpeg"]);

    const cancel = screen.getByRole("button", { name: "Cancel" });
    cancel.focus();
    emit(installing);
    const unpacking = screen.getByRole("progressbar", { name: "Installing FFmpeg" });
    expect(unpacking).not.toHaveAttribute("aria-valuenow");
    expect(document.activeElement).toBe(cancel);
    expect(statuses()).toEqual(["Checking and unpacking the archive…"]);

    await download.resolve(null);
    const done = screen.getByRole("dialog", { name: "FFmpeg is installed" });
    expect(statuses()).toEqual(["FFmpeg is installed. You can import music now."]);
    const next = within(done).getByRole("button", { name: "Import a folder" });
    expect(document.activeElement).toBe(next);
    fireEvent.click(next);
    expect(screen.getByRole("dialog", { name: "Import a folder" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "FFmpeg is installed" })).not.toBeInTheDocument();
    expect(useToolsStore.getState().state).toBe("ready");
    expect(statuses()).toEqual([]);
  });

  it("closes the report of a success without opening anything", async () => {
    const download = startDownload();
    await download.resolve(null);
    fireEvent.click(within(screen.getByRole("dialog")).getAllByRole("button", { name: "Close" }).at(-1)!);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(statuses()).toEqual([]);
    expect(dismissed()).toBe(false);
  });

  it("goes on while hidden, shows that on the import button and comes back", async () => {
    startDownload();
    fireEvent.click(screen.getAllByRole("button", { name: "Hide" }).at(-1)!);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    emit(half);
    click("Downloading FFmpeg, 50%");
    expect(screen.getByRole("dialog", { name: "Downloading FFmpeg" })).toBeInTheDocument();
    fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    emit(installing);
    expect(screen.getByRole("button", { name: "Installing FFmpeg" })).toBeInTheDocument();
    expect(installer.cancel).not.toHaveBeenCalled();
    expect(dismissed()).toBe(false);
  });

  it("announces a success that came while hidden, and import works from the button", async () => {
    const download = startDownload();
    fireEvent.click(screen.getAllByRole("button", { name: "Hide" }).at(-1)!);
    await download.resolve(null);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(statuses()).toEqual(["FFmpeg is installed"]);
    click("Import a folder");
    expect(screen.getByRole("dialog", { name: "Import a folder" })).toBeInTheDocument();
    expect(statuses()).toEqual([]);
  });

  it("shows on the button a failure that came while hidden", async () => {
    const download = startDownload();
    fireEvent.click(screen.getAllByRole("button", { name: "Hide" }).at(-1)!);
    await download.reject("noSpace");
    expect(statuses()).toEqual([translate("en", "error.noSpace")]);
    click("FFmpeg not installed");
    expect(screen.getByRole("alert")).toHaveTextContent(translate("en", "error.noSpace"));
    click("Close");
    expect(screen.getByRole("button", { name: "Import a folder" })).toBeInTheDocument();
    expect(statuses()).toEqual([]);
  });

  it("returns to the offer after a cancel without calling it an error", async () => {
    const download = startDownload();
    click("Cancel");
    expect(installer.cancel).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveAttribute("aria-disabled", "true");
    expect(statuses()).toEqual(["Cancelling…"]);
    await download.reject("toolsCancelled");
    expect(screen.getByRole("dialog", { name: "Import needs FFmpeg" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(document.activeElement).toHaveTextContent("Download");
    emit(half);
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  });

  it.each(["downloadFailed", "wrongArchive", "noSpace", "installFailed", "toolsBusy"] as const)(
    "explains %s on the offer and lets the user try again",
    async (code) => {
      const download = startDownload();
      await download.reject(code);
      const window = screen.getByRole("dialog", { name: "Import needs FFmpeg" });
      expect(within(window).getByRole("alert")).toHaveTextContent(translate("en", ERROR_MESSAGE[code]));
      const needsArchive = code === "downloadFailed" || code === "wrongArchive";
      expect(window.querySelector("details")?.open).toBe(needsArchive);
      expect(within(window).getByRole("button", { name: "Choose the archive from disk" })).not.toHaveAttribute(
        "aria-disabled",
        "true",
      );
      vi.mocked(installer.download).mockReturnValue(new Promise(() => {}));
      click("Download");
      expect(installer.download).toHaveBeenCalledTimes(2);
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    },
  );

  it("names the network and the way through the disk when the download fails", () => {
    expect(translate("en", "error.downloadFailed")).toMatch(/network.*choose it from disk/);
    expect(translate("ru", "error.downloadFailed")).toMatch(/сеть.*на диске/);
  });

  it("stays on the offer when the file dialog is closed without a choice", async () => {
    const picking = pending<boolean>();
    vi.mocked(installer.pickArchive).mockReturnValue(picking.promise);
    openWindow();
    click("Choose the archive from disk");
    expect(statuses()).toEqual(["Choose the archive in the window that opened."]);
    expect(screen.getByRole("button", { name: "Download" })).toHaveAttribute("aria-disabled", "true");
    click("Download");
    click("Not now");
    expect(installer.download).not.toHaveBeenCalled();
    await picking.resolve(false);
    expect(screen.getByRole("dialog", { name: "Import needs FFmpeg" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Download" })).toHaveAttribute("aria-disabled", "false");
  });

  it("installs from a picked archive", async () => {
    const picking = pending<boolean>();
    vi.mocked(installer.pickArchive).mockReturnValue(picking.promise);
    openWindow();
    click("Choose the archive from disk");
    emit(installing);
    expect(screen.getByRole("progressbar", { name: "Installing FFmpeg" })).toBeInTheDocument();
    await picking.resolve(true);
    expect(screen.getByRole("dialog", { name: "FFmpeg is installed" })).toBeInTheDocument();
  });

  it("explains a picked file that is not the archive", async () => {
    const picking = pending<boolean>();
    vi.mocked(installer.pickArchive).mockReturnValue(picking.promise);
    openWindow();
    click("Choose the archive from disk");
    emit(installing);
    await picking.reject("wrongArchive");
    expect(screen.getByRole("alert")).toHaveTextContent("not the exact FFmpeg archive");
  });

  it("shows progress that arrives before the command answers", () => {
    vi.mocked(installer.download).mockImplementation(() => {
      useToolsStore.getState().onProgress(half);
      return new Promise(() => {});
    });
    openWindow();
    click("Download");
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", String(half.received));
  });

  it("speaks Russian", async () => {
    useLocaleStore.setState({ locale: "ru" });
    render(
      <>
        <ImportButton compact={false} />
        <ToolsDialog />
      </>,
    );
    click("Импорт папки");
    const window = screen.getByRole("dialog", { name: "Для импорта нужен FFmpeg" });
    expect(window).toHaveTextContent("Размер загрузки79 МБ");
    expect(window).toHaveTextContent("GitHub увидит ваш IP-адрес.");
    for (const name of ["Скачать", "Выбрать архив на диске", "Не сейчас"]) {
      expect(within(window).getByRole("button", { name })).toBeInTheDocument();
    }
  });
});
