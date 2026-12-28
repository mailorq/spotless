// SPDX-License-Identifier: GPL-3.0-or-later
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useLocaleStore } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import { translate } from "../../i18n";
import {
  FAILURE_CODES,
  type ImportFinished,
  importer,
  REFUSAL_CODES,
  type ScanPreview,
} from "../../ipc/import";
import { COMMAND_ERRORS } from "../../ipc/invoke";
import { useBrowseStore } from "../../state/browse";
import { useImportStore } from "../../state/import";
import { usePlaylists } from "../../state/library";
import { playlist } from "../../test-fixtures";
import { PlaylistDialogs } from "../playlists/PlaylistDialogs";
import { ImportButton } from "./ImportButton";
import { ImportDialog } from "./ImportDialog";

vi.mock("../../ipc/import", async (original) => ({
  ...(await original<typeof import("../../ipc/import")>()),
  importer: { chooseFolder: vi.fn(), scan: vi.fn(), start: vi.fn(), cancel: vi.fn() },
  listenToImport: vi.fn(),
}));

const preview: ScanPreview = {
  audioFiles: 1234,
  audioBytes: 5 * 1024 ** 3,
  formats: [
    { container: "flac", files: 1000 },
    { container: "mp4", files: 234 },
  ],
  notAudio: 12,
  links: 2,
  tooLarge: 1,
  notFiles: 0,
  unreadable: ["Private", "Old/locked"],
  truncated: true,
};
const folder = { id: 4, name: "Records" };
const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

function renderImport() {
  return render(
    <>
      <ImportButton compact={false} />
      <ImportDialog />
    </>,
  );
}

function finish(report: Partial<ImportFinished>) {
  act(() => {
    useImportStore.getState().onFinished({
      progress: { total: 3, done: 3, imported: 3, duplicates: 0, refused: 0, failed: 0, updated: 0 },
      refused: [],
      failed: [],
      converted: [],
      stopped: null,
      playlist: null,
      ...report,
    });
    useImportStore.getState().show();
  });
}

async function toPreview() {
  renderImport();
  fireEvent.click(screen.getByRole("button", { name: "Import a folder" }));
  fireEvent.click(screen.getByRole("button", { name: "Choose folder" }));
  await flush();
  return screen.getByRole("dialog", { name: "Import a folder" });
}

describe("import dialog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLocaleStore.setState({ locale: "en" });
    useImportStore.setState({ visible: false, phase: { step: "intro" }, storage: "original", playlist: false, error: null });
    usePlaylists.setState({ items: [] });
    vi.mocked(importer.chooseFolder).mockResolvedValue(folder);
    vi.mocked(importer.scan).mockResolvedValue(preview);
    vi.mocked(importer.start).mockResolvedValue(null);
    vi.mocked(importer.cancel).mockResolvedValue(null);
  });

  it("explains the import and closes without doing anything", () => {
    renderImport();
    fireEvent.click(screen.getByRole("button", { name: "Import a folder" }));
    const dialog = screen.getByRole("dialog", { name: "Import a folder" });
    expect(dialog).toHaveTextContent("Nothing in the folder is changed.");
    expect(dialog).toHaveTextContent("Import only music you have the right to use.");
    expect(document.activeElement).toHaveTextContent("Choose folder");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(importer.chooseFolder).not.toHaveBeenCalled();
  });

  it("closes with Escape", () => {
    renderImport();
    fireEvent.click(screen.getByRole("button", { name: "Import a folder" }));
    fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    expect(useImportStore.getState().visible).toBe(false);
  });

  it("shows what the scan found", async () => {
    const dialog = await toPreview();
    expect(dialog).toHaveTextContent("Records");
    expect(dialog).toHaveTextContent("1,234 audio files, 5 GB");
    const formats = within(dialog).getByRole("region", { name: "Formats" });
    expect(formats).toHaveTextContent("FLAC1,000");
    expect(formats).toHaveTextContent("MP4 / M4A234");
    const skipped = within(dialog).getByRole("region", { name: "Skipped" });
    expect(skipped).toHaveTextContent("Not audio12");
    expect(skipped).toHaveTextContent("Links (not followed)2");
    expect(skipped).toHaveTextContent("Too large1");
    expect(skipped).not.toHaveTextContent("Not regular files");
    expect(skipped).toHaveTextContent("Could not be read2");
    expect(within(skipped).getByRole("region", { name: "Could not be read" })).toHaveTextContent("Old/locked");
    expect(dialog).toHaveTextContent("only part of it was scanned");
    expect(within(dialog).getByRole("radio", { name: "Keep the original" })).toBeChecked();
  });

  it("warns about the quality loss of MP3 before the import starts", async () => {
    const dialog = await toPreview();
    expect(dialog).not.toHaveTextContent("MP3 discards part of the sound");
    const mp3 = within(dialog).getByRole("radio", { name: "Convert to MP3" });
    fireEvent.click(mp3);
    expect(mp3).toHaveAccessibleDescription(/loses quality.*MP3 discards part of the sound/);
    fireEvent.click(within(dialog).getByRole("button", { name: "Start import" }));
    await flush();
    expect(importer.start).toHaveBeenCalledWith(4, "mp3", false);
  });

  it("does not offer to start when the folder holds no audio", async () => {
    vi.mocked(importer.scan).mockResolvedValue({ ...preview, audioFiles: 0, audioBytes: 0, formats: [] });
    const dialog = await toPreview();
    expect(dialog).toHaveTextContent("This folder has no audio files that Spotless can import.");
    expect(within(dialog).queryByRole("button", { name: "Start import" })).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("group", { name: "How to keep the audio" })).not.toBeInTheDocument();
  });

  it("stops a scan that takes long", async () => {
    vi.mocked(importer.scan).mockReturnValue(new Promise(() => {}));
    renderImport();
    fireEvent.click(screen.getByRole("button", { name: "Import a folder" }));
    fireEvent.click(screen.getByRole("button", { name: "Choose folder" }));
    await flush();
    expect(screen.getByRole("progressbar", { name: "Looking through Records…" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(importer.cancel).toHaveBeenCalledOnce();
  });

  it("shows the progress, goes on while hidden and stops on request", async () => {
    const dialog = await toPreview();
    fireEvent.click(within(dialog).getByRole("button", { name: "Start import" }));
    await flush();
    act(() =>
      useImportStore.getState().onProgress({ total: 1234, done: 617, imported: 600, duplicates: 10, refused: 5, failed: 2, updated: 0 }),
    );
    const progress = screen.getByRole("progressbar", { name: "Importing" });
    expect(progress).toHaveAttribute("aria-valuenow", "617");
    expect(progress).toHaveAttribute("aria-valuetext", "617 of 1,234 checked");
    expect(screen.getByRole("dialog", { name: "Importing Records" })).toHaveTextContent("Already in the library10");

    fireEvent.click(screen.getAllByRole("button", { name: "Hide" }).at(-1)!);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const status = screen.getByRole("button", { name: "Importing, 50%" });
    fireEvent.click(status);
    fireEvent.click(screen.getByRole("button", { name: "Stop import" }));
    expect(importer.cancel).toHaveBeenCalledOnce();
    expect(screen.getByRole("dialog")).toHaveTextContent("Stopping after the files in progress…");
  });

  it("repeats in the report what the scan skipped", async () => {
    const dialog = await toPreview();
    fireEvent.click(within(dialog).getByRole("button", { name: "Start import" }));
    await flush();
    act(() =>
      useImportStore.getState().onFinished({
        progress: { total: 1234, done: 1234, imported: 1234, duplicates: 0, refused: 0, failed: 0, updated: 0 },
        refused: [],
        failed: [],
        converted: [],
        stopped: null,
        playlist: null,
      }),
    );
    const skipped = within(screen.getByRole("dialog", { name: "Import finished" })).getByRole("region", {
      name: "Skipped",
    });
    expect(skipped).toHaveTextContent("Not audio12");
    expect(skipped).toHaveTextContent("Could not be read2");
  });

  it("reports refused and failed files with their reasons in words", async () => {
    const report: ImportFinished = {
      progress: { total: 10, done: 6, imported: 2, duplicates: 1, refused: 2, failed: 1, updated: 1 },
      refused: [
        { path: "a/cut.flac", reason: "truncated" },
        { path: "b/long.mp3", reason: "tooLong" },
      ],
      failed: [{ path: "c/gone.mp3", reason: "io" }],
      converted: [],
      stopped: "noSpace",
      playlist: null,
    };
    renderImport();
    act(() => useImportStore.getState().onFinished(report));
    expect(screen.getByRole("status")).toHaveTextContent("Import finished: 2 imported, 2 refused, 1 failed.");
    fireEvent.click(screen.getByRole("button", { name: "Import report" }));
    const dialog = screen.getByRole("dialog", { name: "Import stopped: the disk is full" });
    expect(dialog).toHaveTextContent("4 files were not tried.");
    expect(dialog).toHaveTextContent("Tags updated1");
    expect(dialog).toHaveTextContent("Free some space");
    const refused = within(dialog).getByRole("region", { name: "Refused files" });
    expect(refused).toHaveTextContent("a/cut.flacThe file is shorter than its header says: it is cut off.");
    expect(refused).toHaveTextContent("b/long.mp3The audio is longer than allowed.");
    expect(within(dialog).getByRole("region", { name: "Files that failed" })).toHaveTextContent(
      "c/gone.mp3The file could not be read, or the work folder could not be written.",
    );
    fireEvent.click(within(dialog).getByRole("button", { name: "Done" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Import a folder" })).toBeInTheDocument();
  });

  it("names the files whose original audio could not be kept", () => {
    renderImport();
    act(() =>
      useImportStore.getState().onFinished({
        progress: { total: 3, done: 3, imported: 3, duplicates: 0, refused: 0, failed: 0, updated: 0 },
        refused: [],
        failed: [],
        converted: ["voice/note.opus"],
        stopped: null,
        playlist: null,
      }),
    );
    act(() => useImportStore.getState().show());
    const dialog = screen.getByRole("dialog", { name: "Import finished" });
    expect(within(dialog).getByRole("region", { name: "Converted to MP3" })).toHaveTextContent("voice/note.opus");
    expect(dialog).toHaveTextContent("Spotless cannot play the original format of these files.");
  });

  it("leaves the import and says so when it ended on an internal error", () => {
    renderImport();
    act(() =>
      useImportStore.getState().onFinished({
        progress: { total: 5, done: 2, imported: 2, duplicates: 0, refused: 0, failed: 0, updated: 0 },
        refused: [],
        failed: [],
        converted: [],
        stopped: "failed",
        playlist: null,
      }),
    );
    act(() => useImportStore.getState().show());
    const dialog = screen.getByRole("dialog", { name: "Import stopped by an internal error" });
    expect(dialog).toHaveTextContent("3 files were not tried.");
    expect(screen.queryByRole("button", { name: "Stop import" })).not.toBeInTheDocument();
  });

  it("names a cancelled import as stopped", () => {
    renderImport();
    act(() =>
      useImportStore.getState().onFinished({
        progress: { total: 3, done: 3, imported: 3, duplicates: 0, refused: 0, failed: 0, updated: 0 },
        refused: [],
        failed: [],
        converted: [],
        stopped: "cancelled",
        playlist: null,
      }),
    );
    act(() => useImportStore.getState().show());
    expect(screen.getByRole("dialog", { name: "Import stopped" })).toBeInTheDocument();
  });

  it("explains every command error and offers to stop a running import", async () => {
    renderImport();
    act(() => useImportStore.getState().show());
    for (const code of COMMAND_ERRORS) {
      act(() => useImportStore.setState({ error: code }));
      expect(screen.getByRole("alert")).toHaveTextContent(translate("en", ERROR_MESSAGE[code]));
    }
    act(() => useImportStore.setState({ error: "importUnavailable" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Import is not available: it needs FFmpeg");
    act(() => useImportStore.setState({ error: "importRunning" }));
    fireEvent.click(screen.getByRole("button", { name: "Stop it" }));
    expect(importer.cancel).toHaveBeenCalledOnce();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("offers to make a playlist of the folder, and only when it is asked for", async () => {
    const dialog = await toPreview();
    const box = within(dialog).getByRole("checkbox", { name: "Make a playlist from this folder" });
    expect(box).not.toBeChecked();
    expect(box).toHaveAccessibleDescription(/It is called “Records”/);
    fireEvent.click(box);
    fireEvent.click(within(dialog).getByRole("button", { name: "Choose another folder" }));
    await flush();
    const next = within(dialog).getByRole("checkbox", { name: /Make a playlist from this folder/ });
    expect(next).not.toBeChecked();
    fireEvent.click(next);
    fireEvent.click(within(dialog).getByRole("button", { name: "Start import" }));
    await flush();
    expect(importer.start).toHaveBeenCalledWith(4, "original", true);
  });

  it("does not offer a playlist of a folder without audio", async () => {
    vi.mocked(importer.scan).mockResolvedValue({ ...preview, audioFiles: 0, audioBytes: 0, formats: [] });
    const dialog = await toPreview();
    expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument();
  });

  it("opens the playlist it has made, under the name it has by then", () => {
    render(
      <>
        <main id="main" tabIndex={-1} />
        <ImportDialog />
        <PlaylistDialogs />
      </>,
    );
    const made = playlist("p1", { name: "Records", trackCount: 1 });
    finish({ playlist: { state: "created", playlist: made } });
    expect(screen.getByRole("dialog")).toHaveTextContent("Made the playlist “Records” with 1 track.");
    act(() => usePlaylists.setState({ items: [{ ...made, name: "Old records", trackCount: 3 }] }));
    expect(screen.getByRole("dialog")).toHaveTextContent("Made the playlist “Old records” with 3 tracks.");
    fireEvent.click(screen.getByRole("button", { name: "Open playlist" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(useBrowseStore.getState().view).toEqual({
      kind: "playlist",
      playlist: { ...made, name: "Old records", trackCount: 3 },
    });
    expect(document.activeElement).toHaveAttribute("id", "main");
  });

  it("does not offer to open a playlist that was deleted since", () => {
    renderImport();
    finish({ playlist: { state: "created", playlist: playlist("p1", { name: "Records" }) } });
    expect(screen.getByRole("button", { name: "Open playlist" })).toBeInTheDocument();
    act(() => usePlaylists.setState({ items: [playlist("p2")], complete: true }));
    expect(screen.queryByRole("button", { name: "Open playlist" })).not.toBeInTheDocument();
    expect(screen.getByRole("dialog")).not.toHaveTextContent("Made the playlist");
    act(() => usePlaylists.setState({ items: [], complete: false }));
  });

  it("says why there is no playlist", () => {
    renderImport();
    finish({ stopped: "cancelled", playlist: { state: "skipped" } });
    expect(screen.getByRole("dialog")).toHaveTextContent(
      "The playlist was not made because the import stopped. Import the folder again to make it.",
    );
    finish({ playlist: { state: "skipped" } });
    expect(screen.getByRole("dialog")).toHaveTextContent("The playlist was not made because no file could be imported.");
    finish({ playlist: { state: "failed", error: "noSpace" } });
    expect(screen.getByRole("dialog")).toHaveTextContent(
      `The playlist could not be made. ${translate("en", ERROR_MESSAGE.noSpace)}`,
    );
    finish({});
    expect(screen.getByRole("dialog")).not.toHaveTextContent("playlist");
    expect(screen.queryByRole("button", { name: "Open playlist" })).not.toBeInTheDocument();
  });

  it("has words for every refusal and failure", () => {
    for (const code of REFUSAL_CODES) expect(translate("en", `refusal.${code}`)).not.toBe("");
    for (const code of FAILURE_CODES) expect(translate("en", `failure.${code}`)).not.toBe("");
  });
});
