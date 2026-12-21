// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../../i18n";
import type { View } from "../../state/browse";
import { Cover, initialOf } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";

interface ViewHeaderProps {
  view: View;
  /** Number of tracks when it is known: from the list once it is complete, else from the view. */
  count: number | null;
  onPlay: (() => void) | null;
}

export function ViewHeader({ view, count, onPlay }: ViewHeaderProps) {
  const { t, tn, locale } = useT();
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
  }
  if (count !== null) meta.push(tn("tracks.count", count));

  return (
    <div className="view__header">
      {view.kind === "all" && <Cover seed="all" size="view" glyph="note" accent />}
      {view.kind === "playlist" && <Cover seed={view.playlist.id} size="view" glyph="playlist" />}
      {view.kind === "album" && <Cover seed={view.album.id} size="view" />}
      {view.kind === "artist" && (
        <Cover seed={view.artist.id} size="view" round letter={initialOf(view.artist.name, locale)} />
      )}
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
    </div>
  );
}
