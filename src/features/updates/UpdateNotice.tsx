// SPDX-License-Identifier: GPL-3.0-or-later
import { useId } from "react";
import { useT } from "../../i18n";
import { useUpdateStore } from "../../state/updates";
import { PageFailure, UpdateAction } from "./UpdateAction";

/** The release the notice is about, unless there is none or the user put it off. */
function useNoticed() {
  return useUpdateStore((store) => (store.putOff ? null : store.release));
}

/**
 * Reads the notice out when it appears. It stands apart from the notice, which is mounted anew
 * with every screen and would be read out again.
 */
export function UpdateAnnouncement() {
  const { t } = useT();
  const release = useNoticed();
  return (
    <p className="visually-hidden" role="status">
      {release ? t("update.available", { version: release.version }) : ""}
    </p>
  );
}

/** Says that a newer release exists. It stays until the user acts on it or puts it off. */
export function UpdateNotice() {
  const { t } = useT();
  const release = useNoticed();
  const later = useUpdateStore((store) => store.later);
  const textId = useId();
  if (!release) return null;

  const putOff = () => {
    later();
    // The notice goes with the button that had the focus.
    const next = document.getElementById("main") ?? document.getElementById("setup-title");
    next?.focus({ preventScroll: true });
  };

  return (
    <section className="notice notice--info update-notice" aria-labelledby={textId}>
      <p id={textId}>{t("update.available", { version: release.version })}</p>
      <UpdateAction canInstall={release.canInstall} />
      <button type="button" className="button button--quiet" onClick={putOff}>
        {t("update.later")}
      </button>
      <PageFailure />
    </section>
  );
}
