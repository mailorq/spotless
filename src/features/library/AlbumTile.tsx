// SPDX-License-Identifier: GPL-3.0-or-later
import { type CSSProperties, memo } from "react";
import { useT } from "../../i18n";
import type { AlbumItem } from "../../ipc/library";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";

interface AlbumTileProps {
  album: AlbumItem;
  index: number;
  /** Number of albums, or -1 while it is not known. */
  setSize: number;
  /** A track of this album is the one in the player. */
  current: boolean;
  /** The queue was started from this album and one of its tracks is current. */
  queued: boolean;
  playing: boolean;
  tabStop: boolean;
  /** Its place, which the wall turns into pixels: a tile does not render when all of them get another size. */
  column: number;
  row: number;
  onFocus: (index: number) => void;
  onOpen: (album: AlbumItem) => void;
  onPlay: (album: AlbumItem, queued: boolean) => void;
}

/** The cover of an album, on the wall or in the header of the album, whichever is on the page. */
export function coverOf(album: string): HTMLElement | null {
  return document.querySelector(`.view__header .cover, [data-album="${album}"] .cover`);
}

/** A cover on the wall: it opens the album, and the button on it plays the album without opening it. */
export const AlbumTile = memo(function AlbumTile({
  album,
  index,
  setSize,
  current,
  queued,
  playing,
  tabStop,
  column,
  row,
  onFocus,
  onOpen,
  onPlay,
}: AlbumTileProps) {
  const { t } = useT();
  const { title } = album;
  const about = [album.artist, album.year].filter((part) => part !== null);
  const playLabel = playing ? t("player.pause") : t("library.play", { title });
  return (
    <li
      className={current ? "tile tile--current" : "tile"}
      data-album={album.id}
      aria-posinset={index + 1}
      aria-setsize={setSize}
      style={{ "--column": column, "--row": row } as CSSProperties}
    >
      <button
        type="button"
        className="tile__open"
        data-index={index}
        aria-label={[current ? `${t("queue.nowPlaying")}: ${title}` : title, ...about].join(", ")}
        tabIndex={tabStop ? 0 : -1}
        onFocus={() => onFocus(index)}
        onClick={() => onOpen(album)}
      >
        <Cover seed={album.id} size="tile" cover={album.cover} />
        <span className="tile__title" title={title}>
          {title}
        </span>
        <span className="tile__caption">{about.join(" • ")}</span>
      </button>
      <button
        type="button"
        // The album it opens has the same button for the keyboard.
        tabIndex={-1}
        className="play-button tile__play"
        aria-label={playLabel}
        title={playLabel}
        onClick={() => onPlay(album, queued)}
      >
        <Icon name={playing ? "pause" : "play"} />
      </button>
    </li>
  );
});
