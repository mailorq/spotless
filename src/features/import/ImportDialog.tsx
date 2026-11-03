// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { type ImportPhase, useImportStore } from "../../state/import";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { ImportError, IntroStep, PreviewStep, ProgressStep, ReportStep, ScanStep } from "./ImportSteps";

function useTitle(phase: ImportPhase): string {
  const { t } = useT();
  switch (phase.step) {
    case "importing":
      return phase.folder ? t("import.importing", { folder: phase.folder.name }) : t("import.importingUnknown");
    case "finished":
      if (phase.report.stopped === "cancelled") return t("import.stopped.cancelled");
      if (phase.report.stopped === "noSpace") return t("import.stopped.noSpace");
      if (phase.report.stopped === "failed") return t("import.stopped.failed");
      return t("import.finished");
    default:
      return t("import.title");
  }
}

/** Choose a folder, look at what it holds, start, follow the progress, read the report. */
export function ImportDialog() {
  const { t } = useT();
  const visible = useImportStore((store) => store.visible);
  const phase = useImportStore((store) => store.phase);
  const error = useImportStore((store) => store.error);
  const hide = useImportStore((store) => store.hide);
  const title = useTitle(phase);
  const closeLabel = phase.step === "importing" ? t("import.hide") : t("common.close");

  return (
    <Dialog open={visible} onClose={hide} labelledBy="import-title" className="import">
      <div className="dialog__head">
        <h2 id="import-title" className="dialog__title">
          {title}
        </h2>
        <button type="button" className="icon-button" aria-label={closeLabel} title={closeLabel} onClick={hide}>
          <Icon name="close" />
        </button>
      </div>
      {error !== null && <ImportError error={error} />}
      {(phase.step === "intro" || phase.step === "choosing") && <IntroStep choosing={phase.step === "choosing"} />}
      {phase.step === "scanning" && <ScanStep folder={phase.folder} />}
      {(phase.step === "preview" || phase.step === "starting") && (
        <PreviewStep folder={phase.folder} preview={phase.preview} starting={phase.step === "starting"} />
      )}
      {phase.step === "importing" && <ProgressStep progress={phase.progress} stopping={phase.stopping} />}
      {phase.step === "finished" && <ReportStep report={phase.report} preview={phase.preview} />}
    </Dialog>
  );
}
