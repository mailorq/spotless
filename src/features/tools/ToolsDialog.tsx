// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import type { MessageKey } from "../../i18n/messages";
import { type InstallPhase, useToolsStore } from "../../state/tools";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { DeclinedStep, DoneStep, OfferStep, RunningStep } from "./ToolsSteps";

const TITLES: Record<InstallPhase["step"], MessageKey> = {
  offer: "tools.title",
  choosing: "tools.title",
  declined: "tools.declined.title",
  downloading: "tools.downloading",
  installing: "tools.installing",
  done: "tools.done.title",
};

/** What a screen reader hears when the step changes; the byte counts are left to the progress bar. */
function useAnnouncement(phase: InstallPhase, stopping: boolean): string {
  const { t } = useT();
  if (stopping) return t("tools.cancelling");
  switch (phase.step) {
    case "choosing":
      return t("tools.choosing");
    case "declined":
      return t("tools.declined.text");
    case "downloading":
      return t("tools.downloading");
    case "installing":
      return t("tools.unpacking");
    case "done":
      return `${t("tools.done.title")}. ${t("tools.done.text")}`;
    default:
      return "";
  }
}

/** Offers ffmpeg and ffprobe, follows their installation and leads on to the import. */
export function ToolsDialog() {
  const { t } = useT();
  const visible = useToolsStore((store) => store.visible);
  const phase = useToolsStore((store) => store.phase);
  const stopping = useToolsStore((store) => store.stopping);
  const offer = useToolsStore((store) => store.offer);
  const hide = useToolsStore((store) => store.hide);
  const announcement = useAnnouncement(phase, stopping);
  const running = phase.step === "downloading" || phase.step === "installing";
  const closeLabel = running ? t("import.hide") : t("common.close");

  return (
    <Dialog open={visible} onClose={hide} labelledBy="tools-title" className="tools">
      <div className="dialog__head">
        <h2 id="tools-title" className="dialog__title">
          {t(TITLES[phase.step])}
        </h2>
        <button type="button" className="icon-button" aria-label={closeLabel} title={closeLabel} onClick={hide}>
          <Icon name="close" />
        </button>
      </div>
      {/* Stays in place across the steps, so that a change of its text is announced. */}
      <p className="visually-hidden" role="status">
        {announcement}
      </p>
      {(phase.step === "offer" || phase.step === "choosing") && offer !== null && (
        <OfferStep offer={offer} choosing={phase.step === "choosing"} />
      )}
      {phase.step === "declined" && <DeclinedStep />}
      {(phase.step === "downloading" || phase.step === "installing") && <RunningStep phase={phase} />}
      {phase.step === "done" && <DoneStep />}
    </Dialog>
  );
}
