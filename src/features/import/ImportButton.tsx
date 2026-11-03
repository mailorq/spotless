// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { useImportStore } from "../../state/import";
import { Icon } from "../../ui/Icon";

/**
 * Opens the import dialog. While an import runs or its report waits, the button shows that
 * and brings the dialog back; the end of an import is announced once.
 */
export function ImportButton({ compact }: { compact: boolean }) {
  const { t, num } = useT();
  const phase = useImportStore((store) => store.phase);
  const show = useImportStore((store) => store.show);

  let label = t("import.open");
  let ratio: number | null = null;
  if (phase.step === "importing") {
    const { done, total } = phase.progress;
    ratio = total > 0 ? Math.min(1, done / total) : 0;
    label = t("import.status", { percent: Math.floor(ratio * 100) });
  } else if (phase.step === "finished") {
    label = t("import.statusDone");
  }
  const announcement =
    phase.step === "finished"
      ? t("import.announce", {
          imported: num(phase.report.progress.imported),
          refused: num(phase.report.progress.refused),
          failed: num(phase.report.progress.failed),
        })
      : "";

  return (
    <>
      <button
        type="button"
        className={phase.step === "intro" ? "button import-button" : "button import-button import-button--busy"}
        aria-haspopup="dialog"
        title={compact ? label : undefined}
        onClick={show}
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
