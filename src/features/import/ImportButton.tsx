// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import { useImportStore } from "../../state/import";
import { openImport, useToolsStore } from "../../state/tools";
import { Icon } from "../../ui/Icon";

/**
 * Opens the import dialog, or the offer of ffmpeg while there is none. While an import or that
 * installation runs or its report waits, the button shows it and brings its window back; the
 * end is announced once.
 */
export function ImportButton({ compact }: { compact: boolean }) {
  const { t, num } = useT();
  const phase = useImportStore((store) => store.phase);
  const tools = useToolsStore((store) => store.phase);
  const toolsError = useToolsStore((store) => store.error);
  const toolsHidden = useToolsStore((store) => !store.visible);
  // A failure that stays means the window was not open when it came.
  const toolsFailed = toolsHidden && toolsError !== null;

  let label = t("import.open");
  let ratio: number | null = null;
  if (tools.step === "downloading") {
    ratio = tools.total > 0 ? Math.min(1, tools.received / tools.total) : 0;
    label = t("tools.status.downloading", { percent: Math.floor(ratio * 100) });
  } else if (tools.step === "installing") {
    label = t("tools.installing");
  } else if (toolsFailed) {
    label = t("tools.status.failed");
  } else if (phase.step === "importing") {
    const { done, total } = phase.progress;
    ratio = total > 0 ? Math.min(1, done / total) : 0;
    label = t("import.status", { percent: Math.floor(ratio * 100) });
  } else if (phase.step === "finished") {
    label = t("import.statusDone");
  }

  let announcement = "";
  if (phase.step === "finished") {
    announcement = t("import.announce", {
      imported: num(phase.report.progress.imported),
      refused: num(phase.report.progress.refused),
      failed: num(phase.report.progress.failed),
    });
  } else if (toolsFailed) {
    announcement = t(ERROR_MESSAGE[toolsError]);
  } else if (toolsHidden && tools.step === "done") {
    announcement = t("tools.done.title");
  }

  const idle = phase.step === "intro" && tools.step !== "downloading" && tools.step !== "installing" && !toolsFailed;

  return (
    <>
      <button
        type="button"
        className={idle ? "button import-button" : "button import-button import-button--busy"}
        aria-haspopup="dialog"
        title={compact ? label : undefined}
        onClick={openImport}
      >
        <Icon name="folder" />
        <span className={compact ? "visually-hidden" : undefined}>{label}</span>
        {ratio !== null && (
          <span className="import-button__meter" aria-hidden="true">
            <span style={{ transform: `scaleX(${ratio})` }} />
          </span>
        )}
      </button>
      <p className="visually-hidden" role="status">
        {announcement}
      </p>
    </>
  );
}
