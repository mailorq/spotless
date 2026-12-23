// SPDX-License-Identifier: GPL-3.0-or-later
import { useState } from "react";
import { useT } from "../../i18n";
import { useTrackList, type View } from "../../state/browse";
import { showResults, useSearchStore } from "../../state/search";
import { Cover, initialOf } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { PlaylistMenu } from "../playlists/PlaylistMenu";
import { GROUP_TITLE, GroupCover } from "./GroupCover";

interface ViewHeaderProps {
  view: View;
  /** Number of tracks when it is known: from the list once it is complete, else from the view. */
  count: number | null;
  onPlay: (() => void) | null;
}

export function ViewHeader({ view, count, onPlay }: ViewHeaderProps) {
  const { t, tn, locale } = useT();
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const searched = useSearchStore((store) => store.results !== null);
  // An album has the cover its first track shows. Once that is loaded, it is newer than what the
  // album was opened with.
  const firstCover = useTrackList((store) => store.items[0]?.track.cover);
  const meta: string[] = [];
  let kind: string | null = null;
  let title: string;

  switch (view.kind) {
    case "all":
      title = t("nav.allTracks");
      meta.push(t("nav.allTracksCaption"));
      break;
    case "playlist":
      kind = t("view.playlist");
      title = view.playlist.name;
      break;
    case "album":
      kind = t("view.album");
      title = view.album.title;
      if (view.album.artist) meta.push(view.album.artist);
      if (view.album.year !== null) meta.push(String(view.album.year));
      break;
    case "artist":
      kind = t("view.artist");
      title = view.artist.name;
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

  return (
    <div className="view__header">
      {searched && view.kind !== "search" && (
        <div className="view__back">
          <button type="button" className="button button--quiet" onClick={() => showResults("left")}>
            <Icon name="back" />
            {t("search.back")}
          </button>
        </div>
      )}
      {view.kind === "all" && <Cover seed="all" size="view" glyph="note" accent />}
      {view.kind === "playlist" && (
        <Cover seed={view.playlist.id} size="view" cover={view.playlist.cover} glyph="playlist" />
      )}
      {view.kind === "album" && (
        <Cover seed={view.album.id} size="view" cover={firstCover === undefined ? view.album.cover : firstCover} />
      )}
      {view.kind === "artist" && (
        <Cover seed={view.artist.id} size="view" round letter={initialOf(view.artist.name, locale)} />
      )}
      {(view.kind === "noAlbum" || view.kind === "noArtist") && <GroupCover group={view.kind} size="view" />}
      <div className="view__text">
        {kind && <p className="view__kind">{kind}</p>}
        <h2 id="view-title" className="view__title" title={title}>
          {title}
        </h2>
        {meta.length > 0 && <p className="view__meta">{meta.join(" • ")}</p>}
      </div>
      {onPlay && (
        <button type="button" className="button button--primary view__play" onClick={onPlay}>
          <Icon name="play" />
          {t("view.playAll")}
        </button>
      )}
      {view.kind === "playlist" && (
        <button
          id="playlist-more"
          type="button"
          className="icon-button view__more"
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
