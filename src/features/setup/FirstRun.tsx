// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef } from "react";
import { useLayout } from "../../app/layout";
import { lightStyle } from "../../app/windowLight";
import { useT } from "../../i18n";
import { ERROR_MESSAGE } from "../../i18n/errors";
import type { MessageKey } from "../../i18n/messages";
import type { CommandError } from "../../ipc/invoke";
import type { FolderOffer, LibraryLocation } from "../../ipc/location";
import { updatesSupported } from "../../ipc/platform";
import { type LocationBusy, useLocationStore } from "../../state/location";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { OWN_RECORD, toneOf, TONES } from "../../ui/light";
import { FolderDetails } from "./FolderDetails";

/** The first start, a lost settings file, a recorded library that did not open, or no answer at all. */
type Variant = "welcome" | "lost" | "failed" | "unreadable";

const OWN_LIGHT = TONES[toneOf(OWN_RECORD)]!;

const TITLES: Record<Variant, MessageKey> = {
  welcome: "setup.welcome.title",
  lost: "setup.lost.title",
  failed: "setup.failed.title",
  unreadable: "setup.unreadable.title",
};

function variantOf(location: LibraryLocation | null): Variant {
  if (location === null) return "unreadable";
  if (location.state === "failed") return "failed";
  return location.state === "notChosen" && location.settingsLost ? "lost" : "welcome";
}

function useStatus(busy: LocationBusy | null, offer: FolderOffer | null): string {
  const { t } = useT();
  switch (busy) {
    case "suggesting":
      return t("setup.suggesting");
    case "choosing":
      return t("import.choosing");
    case "using":
      return offer?.existing ? t("setup.opening") : t("setup.creating");
    case "retrying":
      return t("setup.opening");
    default:
      return "";
  }
}

function ErrorNotice({ error, alert = true }: { error: CommandError; alert?: boolean }) {
  const { t } = useT();
  return (
    <div className="notice notice--error" role={alert ? "alert" : undefined}>
      <Icon name="warning" />
      <p>{t(ERROR_MESSAGE[error])}</p>
    </div>
  );
}

/** The folder the library goes into, and what the user should know before confirming it. */
function OfferSection({ title, offer, waiting }: { title: MessageKey; offer: FolderOffer | null; waiting: boolean }) {
  const { t } = useT();
  return (
    <section className="setup__section" aria-labelledby="setup-offer" aria-busy={waiting}>
      <h2 id="setup-offer" className="dialog__subtitle">
        {t(title)}
      </h2>
      {offer !== null ? (
        <FolderDetails
          path={offer.path}
          availableBytes={offer.availableBytes}
          existing={offer.existing}
          lowSpace={offer.lowSpace}
          live
        />
      ) : (
        !waiting && <p className="dialog__note">{t("setup.noFolder")}</p>
      )}
      <p className="dialog__note">{t("setup.sizeHint")}</p>
    </section>
  );
}

/** The recorded library that did not open; every failed retry is announced again. */
function FailedSection({ location }: { location: Extract<LibraryLocation, { state: "failed" }> }) {
  const { t } = useT();
  const failures = useLocationStore((store) => store.failures);
  const retrying = useLocationStore((store) => store.busy === "retrying");
  return (
    <section
      className="setup__section"
      aria-labelledby={location.path !== null ? "setup-recorded" : undefined}
      aria-busy={retrying}
    >
      {location.path !== null && (
        <>
          <h2 id="setup-recorded" className="dialog__subtitle">
            {t("setup.folder")}
          </h2>
          <FolderDetails path={location.path} />
        </>
      )}
      <ErrorNotice key={failures} error={location.error} alert={failures > 0} />
    </section>
  );
}

/** Shown until a library is open: where the library goes, or why the recorded one did not open. */
export function FirstRun() {
  const { t } = useT();
  const layout = useLayout();
  const location = useLocationStore((store) => store.location);
  const loadError = useLocationStore((store) => store.loadError);
  const offer = useLocationStore((store) => store.offer);
  const busy = useLocationStore((store) => store.busy);
  const error = useLocationStore((store) => store.error);
  const load = useLocationStore((store) => store.load);
  const choose = useLocationStore((store) => store.choose);
  const confirm = useLocationStore((store) => store.use);
  const retry = useLocationStore((store) => store.retry);
  const variant = variantOf(location);
  const status = useStatus(busy, offer);
  const title = useRef<HTMLHeadingElement>(null);
  const waiting = busy !== null;
  const warning = variant === "failed" || variant === "unreadable";

  useEffect(() => {
    title.current?.focus();
  }, [variant]);

  useEffect(() => {
    if (variant !== "welcome" && variant !== "lost") return;
    const { offer: shown, suggest } = useLocationStore.getState();
    if (shown === null) void suggest();
  }, [variant]);

  // While a command runs the buttons keep the focus but do nothing.
  const run = (command: () => Promise<void>) => () => {
    if (!waiting) void command();
  };
  const chooseFirst = offer === null && variant !== "failed";

  return (
    <div className="setup" data-layout={layout} style={warning ? undefined : lightStyle("now", OWN_LIGHT)}>
      {/* The sections that change are marked busy, not the card: the status in it has to be heard. */}
      <main className="setup__card" aria-labelledby="setup-title">
        <div className={warning ? "setup__art setup__art--warning" : "setup__art"} aria-hidden="true">
          {warning ? <Icon name="warning" /> : <Cover seed={OWN_RECORD} size="tile" />}
        </div>
        <h1 id="setup-title" className="setup__title" tabIndex={-1} ref={title}>
          {t(TITLES[variant])}
        </h1>
        {variant === "welcome" && (
          <>
            <p className="setup__lede">{t(updatesSupported() ? "setup.welcome.about" : "setup.welcome.aboutOffline")}</p>
            <p className="dialog__note">{t("setup.welcome.rights")}</p>
          </>
        )}
        {variant === "lost" && <p className="setup__lede">{t("setup.lost.text")}</p>}
        {location?.state === "failed" && <FailedSection location={location} />}
        {variant === "unreadable" && loadError !== null && <ErrorNotice error={loadError} />}
        {variant !== "unreadable" && (variant !== "failed" || offer !== null) && (
          <OfferSection title={variant === "failed" ? "setup.chosen" : "setup.folder"} offer={offer} waiting={waiting} />
        )}
        {error !== null && <ErrorNotice error={error} />}
        {/* Stays in place, so that a change of its text is announced. */}
        <p className="dialog__status setup__status" role="status">
          {status}
        </p>
        <div className="dialog__actions">
          {variant === "unreadable" ? (
            <button type="button" className="button button--primary" onClick={() => void load()}>
              {t("common.retry")}
            </button>
          ) : (
            <>
              <button
                type="button"
                className={chooseFirst ? "button button--primary" : "button"}
                aria-disabled={waiting}
                onClick={run(choose)}
              >
                {t(chooseFirst ? "setup.chooseFirst" : "setup.choose")}
              </button>
              {variant === "failed" && (
                <button
                  type="button"
                  className={offer === null ? "button button--primary" : "button"}
                  aria-disabled={waiting}
                  onClick={run(retry)}
                >
                  {t("common.retry")}
                </button>
              )}
              {offer !== null && (
                <button type="button" className="button button--primary" aria-disabled={waiting} onClick={run(confirm)}>
                  {t(offer.existing ? "setup.openExisting" : "setup.start")}
                </button>
              )}
            </>
          )}
        </div>
      </main>
    </div>
  );
}
