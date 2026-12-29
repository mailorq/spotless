// SPDX-License-Identifier: GPL-3.0-or-later
import { type KeyboardEvent, memo, useLayoutEffect, useRef } from "react";
import { useT } from "../../i18n";
import { player, type Entry } from "../../ipc/player";
import { useLibraryStore } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { VISIBLE_UPCOMING } from "../../state/playerTracks";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { hasCommand } from "../../ui/keys";
import { useTabStop } from "../../ui/useTabStop";

interface Description {
  title: string;
  artist: string;
  cover: string | null;
  /** Decides the tone of the placeholder: the one its album has everywhere. */
  seed: string;
}

function useDescription() {
  const { t } = useT();
  const byId = useLibraryStore((store) => store.byId);
  useLibraryStore((store) => store.revision);
  return (entry: Entry): Description => {
    const track = byId.get(entry.trackId);
    return {
      title: track?.title || t("track.unknownTitle"),
      artist: track && track.artists.length > 0 ? track.artists.join(", ") : t("track.unknownArtist"),
      cover: track?.cover ?? null,
      seed: track?.albumId ?? entry.trackId,
    };
  };
}

/** Moves the focus between the buttons of the rows; true when `event` was one of the keys for it. */
function moveBetweenRows(event: KeyboardEvent<HTMLElement>): boolean {
  if (hasCommand(event) || event.shiftKey || event.altKey) return false;
  const buttons = [...event.currentTarget.querySelectorAll<HTMLElement>(".queue__row button")];
  const at = buttons.indexOf(event.target as HTMLElement);
  if (at < 0) return false;
  const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: buttons.length - 1 }[event.key];
  if (next === undefined) return false;
  buttons[next]?.focus();
  return true;
}

/**
 * What plays, with its cover, and what follows. The rows have one tab stop between them, so that the player bar is
 * one step away however long the queue is. `onDismiss` is set where the queue covers the list:
 * Escape and the close button hide it.
 */
export const QueuePanel = memo(function QueuePanel({ onDismiss }: { onDismiss?: () => void }) {
  const { t, tn } = useT();
  const queue = usePlayerStore((store) => store.queue);
  const describe = useDescription();
  const panelRef = useRef<HTMLElement | null>(null);
  const current = queue?.current ?? null;
  const upcoming = queue?.upcoming.slice(0, VISIBLE_UPCOMING) ?? [];
  const hidden = (queue?.upcomingTotal ?? 0) - upcoming.length;
  const rows = current ? [current, ...upcoming] : upcoming;
  const [stop, moveStop] = useTabStop(rows.map((entry) => entry.entryId));
  // The panel folds away by itself when the queue runs out; its button is what remains of it.
  useLayoutEffect(() => {
    const panel = panelRef.current;
    return () => {
      if (panel?.contains(document.activeElement)) document.getElementById("queue-toggle")?.focus();
    };
  }, []);
  const row = (index: number) => {
    const entry = rows[index]!;
    return (
      <QueueRow
        entry={entry}
        about={describe(entry)}
        current={entry === current}
        tabStop={index === stop}
        onFocus={() => moveStop(entry.entryId, index)}
      />
    );
  };

  return (
    <aside
      ref={panelRef}
      id="queue-panel"
      className={onDismiss ? "queue queue--overlay" : "queue"}
      aria-labelledby="queue-title"
      aria-describedby={rows.length > 1 ? "queue-hint" : undefined}
      tabIndex={-1}
      onKeyDown={(event) => {
        if (moveBetweenRows(event)) {
          event.preventDefault();
        } else if (onDismiss && event.key === "Escape") {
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
          <p id="queue-hint" className="visually-hidden">
            {t("queue.hint")}
          </p>
          {current && (
            <section aria-labelledby="queue-now">
              <h3 id="queue-now" className="visually-hidden">
                {t("queue.nowPlaying")}
              </h3>
              {row(0)}
            </section>
          )}
          {upcoming.length > 0 && (
            <section aria-labelledby="queue-next">
              <h3 id="queue-next" className="queue__heading">
                {t("queue.next")}
              </h3>
              <ol className="queue__list">
                {upcoming.map((entry, index) => (
                  <li key={entry.entryId}>{row(current ? index + 1 : index)}</li>
                ))}
              </ol>
              {hidden > 0 && <p className="queue__more">{tn("queue.more", hidden)}</p>}
            </section>
          )}
        </>
      )}
    </aside>
  );
});

interface QueueRowProps {
  entry: Entry;
  about: Description;
  current: boolean;
  tabStop: boolean;
  onFocus: () => void;
}

function QueueRow({ entry, about: { title, artist, cover, seed }, current, tabStop, onFocus }: QueueRowProps) {
  const { t } = useT();
  return (
    <div className={current ? "queue__row queue__row--current" : "queue__row"}>
      <Cover seed={seed} size={current ? "tile" : "row"} cover={cover} />
      <div className="queue__text">
        <span className="queue__track">{title}</span>
        <span className="queue__artist">{artist}</span>
      </div>
      <button
        type="button"
        className="icon-button"
        tabIndex={tabStop ? 0 : -1}
        aria-label={t("queue.remove", { title })}
        onFocus={onFocus}
        onClick={() => player.remove(entry.entryId).catch(() => {})}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
