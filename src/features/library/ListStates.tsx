// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import type { MessageKey } from "../../i18n/messages";
import { useBrowseStore } from "../../state/browse";
import type { LibraryProblem } from "../../state/library";
import { openImport } from "../../state/tools";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { OWN_RECORD } from "../../ui/light";

const UNAVAILABLE_MESSAGE: Record<LibraryProblem, MessageKey> = {
  locked: "library.locked",
  tooNew: "library.tooNew",
  other: "library.unavailable",
};

export function LibraryUnavailable({ problem }: { problem: LibraryProblem }) {
  const { t } = useT();
  return (
    <p className="state error-text" role="alert">
      {t(UNAVAILABLE_MESSAGE[problem])}
    </p>
  );
}

export function Loading() {
  const { t } = useT();
  return (
    <p className="state" role="status">
      {t("library.loading")}
    </p>
  );
}

interface LoadFailedProps {
  message?: MessageKey;
  onRetry: () => void;
}

export function LoadFailed({ message = "library.failed", onRetry }: LoadFailedProps) {
  const { t } = useT();
  return (
    <div className="state" role="alert">
      <p className="error-text">{t(message)}</p>
      <button
        type="button"
        className="button"
        onClick={() => {
          onRetry();
          // The button is gone until the answer comes.
          document.getElementById("main")?.focus();
        }}
      >
        {t("common.retry")}
      </button>
    </div>
  );
}

/** Says how tracks get into a playlist: nothing in the view itself adds them. */
export function EmptyPlaylist() {
  const { t } = useT();
  const open = useBrowseStore((store) => store.open);
  return (
    <section className="empty" aria-labelledby="empty-title">
      <span className="empty__art" aria-hidden="true">
        <Icon name="playlist" />
      </span>
      <h3 id="empty-title" className="empty__title">
        {t("playlist.empty")}
      </h3>
      <p className="empty__text">{t("playlist.emptyHint")}</p>
      <button type="button" className="button" onClick={() => open({ kind: "all" })}>
        {t("playlist.browse")}
      </button>
    </section>
  );
}

/** First run and every later start with nothing imported: the way in is the import. */
export function EmptyLibrary() {
  const { t } = useT();
  return (
    <section className="empty empty--library" aria-labelledby="empty-title">
      <span className="empty__record">
        <Cover seed={OWN_RECORD} size="tile" />
      </span>
      <h2 id="empty-title" className="empty__title">
        {t("library.empty")}
      </h2>
      <p className="empty__text">{t("library.emptyHint")}</p>
      <button type="button" className="button button--primary" onClick={openImport}>
        <Icon name="folder" />
        {t("import.open")}
      </button>
    </section>
  );
}
