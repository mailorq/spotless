// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { updateError } from "../../i18n/errors";
import type { UpdateInfo } from "../../ipc/updates";
import { type UpdateStep, useUpdateStore } from "../../state/updates";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { formatSize } from "../import/size";

type Running = Exclude<UpdateStep, { step: "offer" }>;

function Progress({ phase }: { phase: Running }) {
  const { t, locale } = useT();
  let text = t("update.installing");
  let total = 0;
  let received = 0;
  if (phase.step === "downloading") {
    total = phase.total ?? 0;
    received = phase.received;
    if (received === 0) text = t("update.downloading");
    else if (total === 0) text = t("update.received", { received: formatSize(received, locale) });
    else {
      text = t("update.receivedOf", {
        received: formatSize(received, locale),
        total: formatSize(total, locale),
      });
    }
  }
  const known = total > 0;
  const fill = known ? { transform: `scaleX(${Math.min(1, received / total)})` } : undefined;

  return (
    <>
      <div
        className={known ? "meter" : "meter meter--busy"}
        role="progressbar"
        aria-label={phase.step === "downloading" ? t("update.downloading") : t("update.installing")}
        aria-valuemin={known ? 0 : undefined}
        aria-valuemax={known ? total : undefined}
        aria-valuenow={known ? received : undefined}
        aria-valuetext={known ? text : undefined}
      >
        <span className="meter__fill" style={fill} />
      </div>
      <p className="dialog__summary update__amount">{text}</p>
    </>
  );
}

function Offer({ release }: { release: UpdateInfo }) {
  const { t } = useT();
  const phase = useUpdateStore((store) => store.phase);
  const stopping = useUpdateStore((store) => store.stopping);
  const error = useUpdateStore((store) => store.error);
  const cancel = useUpdateStore((store) => store.cancel);
  const install = useUpdateStore((store) => store.install);
  const running = phase.step !== "offer";

  // A screen reader hears the steps; the byte counts are left to the progress bar.
  let announcement = "";
  if (stopping) announcement = t("update.cancelling");
  else if (phase.step === "downloading") announcement = t("update.downloading");
  else if (phase.step === "installing") announcement = t("update.installing");

  return (
    <>
      <div className="dialog__head">
        <h2 id="update-title" className="dialog__title">
          {t("update.title", { version: release.version })}
        </h2>
      </div>
      {release.notes?.trim() && (
        <div className="update__notes" role="region" aria-label={t("update.notes")} tabIndex={0}>
          {release.notes}
        </div>
      )}
      <p id="update-kept" className="dialog__text">
        {t("update.kept")}
      </p>
      {/* Stays in place across the steps, so that a change of its text is announced. */}
      <p className="visually-hidden" role="status">
        {announcement}
      </p>
      {phase.step !== "offer" && <Progress phase={phase} />}
      {stopping && <p className="dialog__status">{t("update.cancelling")}</p>}
      {error !== null && (
        <div className="notice notice--error" role="alert">
          <Icon name="warning" />
          <p>{t(updateError(error))}</p>
        </div>
      )}
      <div className="dialog__actions">
        <button
          type="button"
          className="button"
          aria-disabled={stopping || phase.step === "installing"}
          onClick={cancel}
        >
          {t("common.cancel")}
        </button>
        <button
          type="button"
          className="button button--primary"
          data-autofocus
          aria-disabled={running}
          aria-describedby="update-kept"
          onClick={() => void install()}
        >
          {t("update.install")}
        </button>
      </div>
    </>
  );
}

/** What the release says about itself, and its installation. */
export function UpdateDialog() {
  const release = useUpdateStore((store) => store.release);
  const visible = useUpdateStore((store) => store.visible);
  const dismiss = useUpdateStore((store) => store.dismiss);
  return (
    <Dialog open={visible && release !== null} onClose={dismiss} labelledBy="update-title" className="update">
      {release && <Offer release={release} />}
    </Dialog>
  );
}
