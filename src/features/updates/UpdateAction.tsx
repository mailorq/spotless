// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { useUpdateStore } from "../../state/updates";

/** The way to the release: the dialog that installs it, or its page for a copy that cannot. */
export function UpdateAction({ canInstall }: { canInstall: boolean }) {
  const { t } = useT();
  const show = useUpdateStore((store) => store.show);
  const openPage = useUpdateStore((store) => store.openPage);
  return canInstall ? (
    <button type="button" className="button button--primary" aria-haspopup="dialog" onClick={show}>
      {t("update.open")}
    </button>
  ) : (
    <button type="button" className="button button--primary" onClick={() => void openPage()}>
      {t("update.openPage")}
    </button>
  );
}

export function PageFailure() {
  const { t } = useT();
  const failed = useUpdateStore((store) => store.pageFailed);
  if (!failed) return null;
  return (
    <p className="error-text" role="alert">
      {t("update.pageFailed")}
    </p>
  );
}
