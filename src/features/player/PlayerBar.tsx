// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import { player, type Repeat } from "../../ipc/player";
import type { MessageKey } from "../../i18n/messages";
import { useLibraryStore } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { ProgressBar } from "./ProgressBar";
import { VolumeControl } from "./VolumeControl";

const NEXT_REPEAT: Record<Repeat, Repeat> = { off: "all", all: "one", one: "off" };
const REPEAT_LABEL: Record<Repeat, MessageKey> = {
  off: "player.repeat.off",
  all: "player.repeat.all",
  one: "player.repeat.one",
};

function ignore() {}

interface PlayerBarProps {
  queueOpen: boolean;
  onToggleQueue: () => void;
  /** Narrow windows: the volume slider moves into a popup. */
  compact?: boolean;
}

export function PlayerBar({ queueOpen, onToggleQueue, compact = false }: PlayerBarProps) {
  const { t } = useT();
  const state = usePlayerStore((store) => store.state);
  const track = useLibraryStore((store) => (state?.current ? store.byId.get(state.current.trackId) : undefined));
  const available = state !== null;
  const playing = state?.status === "playing";
  const queue = usePlayerStore((store) => store.queue);
  const hasTrack = Boolean(state?.current);
  // A queue that played to its end still holds its entries, and play or next start it again.
  const hasEntries = hasTrack || (queue?.upcomingTotal ?? 0) > 0;
  const repeat = state?.repeat ?? "off";

  return (
    <section className="player" aria-label={t("player.label")} tabIndex={-1}>
      <div className="player__now">
        {state?.current && (
          <Cover seed={track?.albumId ?? state.current.trackId} size="card" cover={track?.cover} />
        )}
        <div className="player__track">
          {hasTrack ? (
            <>
              <span className="player__title">{track?.title || t("track.unknownTitle")}</span>
              <span className="player__artist">
                {track && track.artists.length > 0 ? track.artists.join(", ") : t("track.unknownArtist")}
              </span>
            </>
          ) : (
            <span className="player__artist">{available ? t("player.nothingPlaying") : t("player.unavailable")}</span>
          )}
          <span className="player__error error-text" role="status" aria-live="polite">
            {state?.error ? t(`player.error.${state.error}`) : ""}
          </span>
        </div>
      </div>

      <div className="player__center">
        <div className="player__controls">
          <button
            type="button"
            className="icon-button"
            aria-label={t("player.shuffle")}
            title={t("player.shuffle")}
            aria-pressed={state?.shuffle ?? false}
            disabled={!available}
            onClick={() => player.setShuffle(!state?.shuffle).catch(ignore)}
          >
            <Icon name="shuffle" />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label={t("player.previous")}
            title={t("player.previous")}
            disabled={!hasTrack}
            onClick={() => player.previous().catch(ignore)}
          >
            <Icon name="previous" />
          </button>
          <button
            type="button"
            className="icon-button icon-button--primary"
            aria-label={playing ? t("player.pause") : t("player.play")}
            title={playing ? t("player.pause") : t("player.play")}
            disabled={!hasEntries}
            onClick={() => player.toggle().catch(ignore)}
          >
            <Icon name={playing ? "pause" : "play"} />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label={t("player.next")}
            title={t("player.next")}
            disabled={!hasEntries}
            onClick={() => player.next().catch(ignore)}
          >
            <Icon name="next" />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label={t(REPEAT_LABEL[repeat])}
            title={t(REPEAT_LABEL[repeat])}
            aria-pressed={repeat !== "off"}
            disabled={!available}
            onClick={() => player.setRepeat(NEXT_REPEAT[repeat]).catch(ignore)}
          >
            <Icon name={repeat === "one" ? "repeatOne" : "repeat"} />
          </button>
        </div>
        <ProgressBar disabled={!hasTrack} />
      </div>

      <div className="player__side">
        <VolumeControl compact={compact} />
        <button
          id="queue-toggle"
          type="button"
          className="icon-button"
          aria-label={queueOpen ? t("queue.hide") : t("queue.show")}
          title={queueOpen ? t("queue.hide") : t("queue.show")}
          aria-expanded={queueOpen}
          aria-controls="queue-panel"
          onClick={onToggleQueue}
        >
          <Icon name="queue" />
        </button>
      </div>
    </section>
  );
}
