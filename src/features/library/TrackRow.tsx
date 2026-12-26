// SPDX-License-Identifier: GPL-3.0-or-later
import { type KeyboardEvent, memo } from "react";
import { useT } from "../../i18n";
import type { ListedTrack } from "../../state/browse";
import { useSelectionStore } from "../../state/selection";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { hasCommand } from "../../ui/keys";
import { PlayingBars } from "../player/PlayingBars";
import { formatTime } from "../player/time";
import { selectByClick } from "./rowSelection";

export interface TrackRowProps {
  entry: ListedTrack;
  /** Index among the rendered rows, which also counts disc headings. */
  rowIndex: number;
  /** Index among the tracks of the list, which is what playing works with. */
  position: number;
  /** Shown in the number column; null when the window is too narrow for it. */
  number: string | null;
  /**
   * Set for the rows of an album, null when it has no artist: they have no covers, since all would
   * be the one above them, and name their artist only when it is another one.
   */
  albumArtist?: string | null;
  current: boolean;
  playing: boolean;
  tabStop: boolean;
  /** Offset and height in pixels from the virtualizer. */
  start: number;
  size: number;
  onPlay: (position: number) => void;
  onToggle: () => void;
  onMenu: (id: string, rowIndex: number, x: number, y: number) => void;
  onFocusRow: (rowIndex: number) => void;
}

export const TrackRow = memo(function TrackRow({
  entry,
  rowIndex,
  position,
  number,
  albumArtist,
  current,
  playing,
  tabStop,
  start,
  size,
  onPlay,
  onToggle,
  onMenu,
  onFocusRow,
}: TrackRowProps) {
  const { t } = useT();
  const { id, track } = entry;
  const selected = useSelectionStore((store) => store.ids.has(id));
  const title = track.title || t("track.unknownTitle");
  const artists = track.artists.length > 0 ? track.artists.join(", ") : t("track.unknownArtist");
  const inAlbum = albumArtist !== undefined;
  const pause = current && playing;
  const duration = track.durationMs === null ? "" : formatTime(track.durationMs);
  // Without it a screen reader would read the names of the two buttons with every row.
  const name = [current ? `${t("queue.nowPlaying")}: ${title}` : title, artists, duration].filter(Boolean).join(", ");

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    if (event.key === "Enter") {
      event.preventDefault();
      onPlay(position);
    } else if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) {
      event.preventDefault();
      const rect = event.currentTarget.getBoundingClientRect();
      onMenu(id, rowIndex, rect.left + rect.width / 2, rect.top + rect.height / 2);
    }
  };

  const playButton = (
    <button
      type="button"
      tabIndex={-1}
      className="tracks__play"
      aria-label={pause ? t("player.pause") : t("library.play", { title })}
      onClick={() => (current ? onToggle() : onPlay(position))}
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <Icon name={pause ? "pause" : "play"} />
    </button>
  );

  let className = "tracks__row";
  if (current) className += " tracks__row--current";
  if (selected) className += " tracks__row--selected";
  return (
    <div
      role="row"
      aria-label={name}
      aria-rowindex={rowIndex + 2}
      aria-selected={selected}
      aria-current={current ? "true" : undefined}
      data-index={rowIndex}
      tabIndex={tabStop ? 0 : -1}
      className={className}
      style={{ transform: `translateY(${start}px)`, height: size }}
      onFocus={(event) => {
        if (event.target === event.currentTarget) onFocusRow(rowIndex);
      }}
      onMouseDown={() => onFocusRow(rowIndex)}
      onClick={(event) => {
        if (!(event.target as Element).closest("button")) selectByClick(id, event);
      }}
      onDoubleClick={(event) => {
        if (!event.shiftKey && !hasCommand(event)) onPlay(position);
      }}
      onKeyDown={onKeyDown}
      onContextMenu={(event) => {
        event.preventDefault();
        onMenu(id, rowIndex, event.clientX, event.clientY);
      }}
    >
      {number !== null && (
        <span role="gridcell" className="tracks__number">
          <span className="tracks__index">{current ? <PlayingBars /> : number}</span>
          {inAlbum && playButton}
        </span>
      )}
      <span role="gridcell" className="tracks__main">
        {!inAlbum && (
          <span className="tracks__cover">
            <Cover seed={track.albumId ?? track.id} size="row" cover={track.cover} />
            {playButton}
          </span>
        )}
        <span className="tracks__text">
          <span className="tracks__title">
            {current && number === null && <PlayingBars />}
            {current && <span className="visually-hidden">{t("queue.nowPlaying")}: </span>}
            {title}
          </span>
          {artists !== albumArtist && <span className="tracks__artists">{artists}</span>}
        </span>
      </span>
      <span role="gridcell" className="tracks__end">
        <button
          type="button"
          tabIndex={-1}
          className="icon-button tracks__more"
          aria-label={t("library.more", { title })}
          aria-haspopup="menu"
          title={t("library.more", { title })}
          onClick={(event) => {
            const rect = event.currentTarget.getBoundingClientRect();
            onMenu(id, rowIndex, rect.left, rect.bottom);
          }}
          onDoubleClick={(event) => event.stopPropagation()}
        >
          <Icon name="more" />
        </button>
        <span className="tracks__duration">{duration}</span>
      </span>
    </div>
  );
});
