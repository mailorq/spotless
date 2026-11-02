// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { player, type Entry } from "../../ipc/player";
import { useLibraryStore } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { Icon } from "../../ui/Icon";

/** Rows rendered at once; the rest is summarized until the list is virtualized. */
export const VISIBLE_UPCOMING = 200;

function useTitle() {
  const { t } = useT();
  const byId = useLibraryStore((store) => store.byId);
  return (entry: Entry) => {
    const track = byId.get(entry.trackId);
    return {
      title: track?.title ?? t("track.unknownTitle"),
      artist: track && track.artists.length > 0 ? track.artists.join(", ") : t("track.unknownArtist"),
    };
  };
}

/** `onDismiss` is set where the queue covers the list: Escape and the close button hide it. */
export function QueuePanel({ onDismiss }: { onDismiss?: () => void }) {
  const { t, tn } = useT();
  const queue = usePlayerStore((store) => store.queue);
  const describe = useTitle();
  const current = queue?.current ?? null;
  const upcoming = queue?.upcoming.slice(0, VISIBLE_UPCOMING) ?? [];
  const hidden = (queue?.upcomingTotal ?? 0) - upcoming.length;

  return (
    <aside
      id="queue-panel"
      className={onDismiss ? "queue queue--overlay" : "queue"}
      aria-labelledby="queue-title"
      tabIndex={-1}
      onKeyDown={(event) => {
        if (onDismiss && event.key === "Escape") {
          event.preventDefault();
          onDismiss();
        }
      }}
    >
      <div className="queue__head">
        <h2 id="queue-title" className="queue__title">
          {t("queue.title")}
        </h2>
        {onDismiss && (
          <button
            type="button"
            className="icon-button"
            aria-label={t("queue.hide")}
            title={t("queue.hide")}
            onClick={onDismiss}
          >
            <Icon name="close" />
          </button>
        )}
      </div>
      {!current && upcoming.length === 0 ? (
        <p className="empty-state">{t("queue.empty")}</p>
      ) : (
        <>
          {current && (
            <section aria-labelledby="queue-now">
              <h3 id="queue-now" className="queue__heading">
                {t("queue.nowPlaying")}
              </h3>
              <QueueRow entry={current} describe={describe} current />
            </section>
          )}
          {upcoming.length > 0 && (
            <section aria-labelledby="queue-next">
              <h3 id="queue-next" className="queue__heading">
                {t("queue.next")}
              </h3>
              <ol className="queue__list">
                {upcoming.map((entry) => (
                  <li key={entry.entryId}>
                    <QueueRow entry={entry} describe={describe} />
                  </li>
                ))}
              </ol>
              {hidden > 0 && <p className="queue__more">{tn("queue.more", hidden)}</p>}
            </section>
          )}
        </>
      )}
    </aside>
  );
}

function QueueRow({
  entry,
  describe,
  current = false,
}: {
  entry: Entry;
  describe: (entry: Entry) => { title: string; artist: string };
  current?: boolean;
}) {
  const { t } = useT();
  const { title, artist } = describe(entry);
  return (
    <div className={current ? "queue__row queue__row--current" : "queue__row"}>
      <div className="queue__text">
        <span className="queue__track">{title}</span>
        <span className="queue__artist">{artist}</span>
      </div>
      <button
        type="button"
        className="icon-button"
        aria-label={t("queue.remove", { title })}
        onClick={() => player.remove(entry.entryId).catch(() => {})}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
