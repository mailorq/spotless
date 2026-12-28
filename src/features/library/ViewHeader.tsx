// SPDX-License-Identifier: GPL-3.0-or-later
import { type ReactNode, useState } from "react";
import { useT } from "../../i18n";
import { useTrackList, type TrackView, viewKey } from "../../state/browse";
import { showResults, useSearchStore } from "../../state/search";
import { backToWall, useWallStore } from "../../state/wall";
import { Cover, initialOf } from "../../ui/Cover";
import { moveCover } from "../../ui/flight";
import { Icon } from "../../ui/Icon";
import { PlaylistMenu } from "../playlists/PlaylistMenu";
import { coverOf } from "./AlbumTile";
import { GROUP_TITLE } from "./GroupCover";

/** Characters from which a title is set smaller, so that more of it fits in its two lines. */
const LONG_TITLE = 28;

interface ViewHeaderProps {
  view: TrackView;
  /** Number of tracks when it is known: from the list once it is complete, else from the view. */
  count: number | null;
  onPlay: (() => void) | null;
}

export function ViewHeader({ view, count, onPlay }: ViewHeaderProps) {
  const { t, tn, locale } = useT();
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const searched = useSearchStore((store) => store.results !== null);
  const fromWall = useWallStore((store) => store.opened) === viewKey(view);
  // An album has the cover its first track shows. Once that is loaded, it is newer than what the
  // album was opened with.
  const firstCover = useTrackList((store) => store.items[0]?.track.cover);
  const meta: string[] = [];
  let title: string;

  switch (view.kind) {
    case "all":
      title = t("nav.allTracks");
      meta.push(t("nav.allTracksCaption"));
      break;
    case "playlist":
      title = view.playlist.name;
      meta.push(t("view.playlist"));
      break;
    case "album":
      title = view.album.title;
      meta.push(t("view.album"));
      if (view.album.artist) meta.push(view.album.artist);
      if (view.album.year !== null) meta.push(String(view.album.year));
      break;
    case "artist":
      title = view.artist.name;
      meta.push(t("view.artist"));
      break;
    case "search":
      title = t("search.title", { query: view.query });
      break;
    case "noAlbum":
    case "noArtist":
      title = t(GROUP_TITLE[view.kind]);
      break;
  }
  if (count !== null) meta.push(tn("tracks.count", count));
  const onBack = () => {
    if (fromWall && view.kind === "album") moveCover(backToWall, () => coverOf(view.album.id));
    else showResults("left");
  };

  // Lists that are no record and nobody's have no picture of their own.
  let cover: ReactNode = null;
  if (view.kind === "playlist") {
    cover = <Cover seed={view.playlist.id} size="view" cover={view.playlist.cover} glyph="playlist" />;
  } else if (view.kind === "album") {
    cover = <Cover seed={view.album.id} size="view" cover={firstCover === undefined ? view.album.cover : firstCover} />;
  } else if (view.kind === "artist") {
    cover = <Cover seed={view.artist.id} size="view" round letter={initialOf(view.artist.name, locale)} />;
  }

  const size = cover === null ? "view__title--list" : title.length > LONG_TITLE ? "view__title--long" : "";

  return (
    <div className="view__header">
      {(fromWall || searched) && view.kind !== "search" && (
        <div className="view__back">
          <button type="button" className="button button--quiet" onClick={onBack}>
            <Icon name="back" />
            {t(fromWall ? "wall.back" : "search.back")}
          </button>
        </div>
      )}
      {cover}
      <div className="view__text">
        <h2 id="view-title" className={`view__title ${size}`} title={title}>
          {title}
        </h2>
        {meta.length > 0 && <p className="view__meta">{meta.join(" • ")}</p>}
        {(onPlay !== null || view.kind === "playlist") && (
          <div className="view__actions">
            {onPlay && (
              <button
                type="button"
                className="play-button"
                aria-label={t("view.playAll")}
                title={t("view.playAll")}
                onClick={onPlay}
              >
                <Icon name="play" />
              </button>
            )}
            {view.kind === "playlist" && (
              <button
                id="playlist-more"
                type="button"
                className="icon-button"
                aria-label={t("library.more", { title })}
                aria-haspopup="menu"
                aria-expanded={menu !== null}
                title={t("view.more")}
                onClick={(event) => {
                  const rect = event.currentTarget.getBoundingClientRect();
                  setMenu({ x: rect.left, y: rect.bottom });
                }}
              >
                <Icon name="more" />
              </button>
            )}
          </div>
        )}
      </div>
      {menu && view.kind === "playlist" && (
        <PlaylistMenu
          playlist={view.playlist}
          from="view"
          x={menu.x}
          y={menu.y}
          onClose={(restoreFocus) => {
            setMenu(null);
            if (restoreFocus) document.getElementById("playlist-more")?.focus();
          }}
        />
      )}
    </div>
  );
}
