// SPDX-License-Identifier: GPL-3.0-or-later
import { useId } from "react";
import { useT } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import type { ToolsOffer } from "../../ipc/tools";
import { type InstallPhase, openImport, useToolsStore } from "../../state/tools";
import { Icon } from "../../ui/Icon";
import { formatSize } from "../import/size";

export function OfferStep({ offer, choosing }: { offer: ToolsOffer; choosing: boolean }) {
  const { t, locale } = useT();
  const error = useToolsStore((store) => store.error);
  const download = useToolsStore((store) => store.download);
  const pickArchive = useToolsStore((store) => store.pickArchive);
  const decline = useToolsStore((store) => store.decline);
  const hintId = useId();
  const facts = [
    ["tools.source", offer.source],
    ["tools.downloadSize", formatSize(offer.downloadBytes, locale)],
    ["tools.diskSize", formatSize(offer.installedBytes, locale)],
    ["tools.license", offer.license],
  ] as const;

  return (
    <>
      <p className="dialog__text">{t("tools.intro")}</p>
      <dl className="facts facts--labelled">
        {facts.map(([key, value]) => (
          <div key={key} className="facts__row">
            <dt>{t(key)}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <p className="dialog__note tools__privacy">{t("tools.privacy")}</p>
      {error !== null && (
        <div className="notice notice--error" role="alert">
          <Icon name="warning" />
          <p>{t(ERROR_MESSAGE[error])}</p>
        </div>
      )}
      {/* Opens by itself when the way past the failure is the file named inside. */}
      <details className="disclosure" open={error === "downloadFailed" || error === "wrongArchive"}>
        <summary>{t("tools.manual")}</summary>
        <p id={hintId} className="dialog__note">
          {t("tools.manualHint")}
        </p>
        {/* Text and not a link: the webview blocks navigation. A field, so the keyboard can copy it. */}
        <textarea
          className="tools__url"
          readOnly
          rows={3}
          spellCheck={false}
          value={offer.url}
          aria-label={t("tools.url")}
          aria-describedby={hintId}
          onFocus={(event) => event.currentTarget.select()}
        />
      </details>
      {choosing && <p className="dialog__status">{t("tools.choosing")}</p>}
      <div className="dialog__actions">
        <button type="button" className="button" aria-disabled={choosing} onClick={decline}>
          {t("tools.notNow")}
        </button>
        <button type="button" className="button" aria-disabled={choosing} onClick={() => void pickArchive()}>
          {t("tools.pick")}
        </button>
        <button
          type="button"
          className="button button--primary"
          data-autofocus
          autoFocus
          aria-disabled={choosing}
          onClick={() => void download()}
        >
          {t("tools.download")}
        </button>
      </div>
    </>
  );
}

export function DeclinedStep() {
  const { t } = useT();
  const hide = useToolsStore((store) => store.hide);
  const back = useToolsStore((store) => store.back);
  return (
    <>
      <p className="notice notice--warning">
        <Icon name="warning" />
        <span>{t("tools.declined.text")}</span>
      </p>
      <div className="dialog__actions">
        <button type="button" className="button" onClick={back}>
          {t("tools.back")}
        </button>
        <button type="button" className="button button--primary" data-autofocus autoFocus onClick={hide}>
          {t("common.close")}
        </button>
      </div>
    </>
  );
}

type Running = Extract<InstallPhase, { step: "downloading" | "installing" }>;

/** One component for both steps, so the focus stays on its button when the download ends. */
export function RunningStep({ phase }: { phase: Running }) {
  const { t, locale } = useT();
  const stopping = useToolsStore((store) => store.stopping);
  const cancel = useToolsStore((store) => store.cancel);
  const hide = useToolsStore((store) => store.hide);
  const download = phase.step === "downloading" ? phase : null;
  const ratio = download && download.total > 0 ? Math.min(1, download.received / download.total) : 0;
  const text = download
    ? t("tools.received", {
        received: formatSize(download.received, locale),
        total: formatSize(download.total, locale),
      })
    : t("tools.unpacking");

  return (
    <>
      <div
        className={download ? "meter" : "meter meter--busy"}
        role="progressbar"
        aria-label={download ? t("tools.downloading") : t("tools.installing")}
        aria-valuemin={download ? 0 : undefined}
        aria-valuemax={download?.total}
        aria-valuenow={download?.received}
        aria-valuetext={download ? text : undefined}
      >
        <span className="meter__fill" style={download ? { transform: `scaleX(${ratio})` } : undefined} />
      </div>
      <p className="dialog__summary tools__amount">{text}</p>
      {stopping && <p className="dialog__status">{t("tools.cancelling")}</p>}
      <p className="dialog__note">{t("tools.background")}</p>
      <div className="dialog__actions">
        <button type="button" className="button" aria-disabled={stopping} onClick={cancel}>
          {t("common.cancel")}
        </button>
        <button type="button" className="button button--primary" data-autofocus autoFocus onClick={hide}>
          {t("import.hide")}
        </button>
      </div>
    </>
  );
}

export function DoneStep() {
  const { t } = useT();
  const hide = useToolsStore((store) => store.hide);
  return (
    <>
      <p className="dialog__text">{t("tools.done.text")}</p>
      <div className="dialog__actions">
        <button type="button" className="button" onClick={hide}>
          {t("common.close")}
        </button>
        <button
          type="button"
          className="button button--primary"
          data-autofocus
          autoFocus
          onClick={() => {
            hide();
            openImport();
          }}
        >
          <Icon name="folder" />
          {t("import.open")}
        </button>
      </div>
    </>
  );
}
