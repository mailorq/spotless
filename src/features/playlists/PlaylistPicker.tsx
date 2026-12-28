// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useT } from "../../i18n";
import type { PlaylistCard } from "../../ipc/playlists";
import { usePlaylists } from "../../state/library";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";

const ROW_REM = 3.5;
/** With fewer playlists than this the list is quicker to look through than to filter. */
const FILTER_FROM = 9;

interface PlaylistPickerProps {
  busy: boolean;
  onPick: (playlist: PlaylistCard) => void;
  onNew: () => void;
}

/** Every playlist, with a filter once there are many, and the way to a new one. */
export function PlaylistPicker({ busy, onPick, onNew }: PlaylistPickerProps) {
  const { t, tn, locale } = useT();
  const all = usePlaylists((store) => store.items);
  const complete = usePlaylists((store) => store.complete);
  const failed = usePlaylists((store) => store.error !== null);
  const [query, setQuery] = useState("");
  const [rem] = useState(() => remToPx(1));
  const filter = useRef<HTMLInputElement>(null);

  const shown = useMemo(() => {
    const wanted = query.trim().toLocaleLowerCase(locale);
    return wanted === "" ? all : all.filter((playlist) => playlist.name.toLocaleLowerCase(locale).includes(wanted));
  }, [all, query, locale]);
  const { scrollRef, virtualizer, active, focusRow, setActive, resetActive, onKeyDown } = useVirtualRows({
    count: shown.length,
    estimateSize: useCallback(() => ROW_REM * rem, [rem]),
    getItemKey: useCallback((index: number) => shown[index]?.id ?? index, [shown]),
  });

  const loadAll = () => void usePlaylists.getState().loadAll();
  const focusFirst = useRef(() => (filter.current ? filter.current.focus() : focusRow(0)));
  useEffect(() => {
    loadAll();
    focusFirst.current();
  }, []);

  return (
    <>
      {all.length >= FILTER_FROM && (
        <div className="field">
          <label className="field__label" htmlFor="playlist-filter">
            {t("playlist.find")}
          </label>
          <input
            ref={filter}
            id="playlist-filter"
            className="field__input"
            type="search"
            autoComplete="off"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              resetActive();
              virtualizer.scrollToOffset(0);
            }}
            onKeyDown={(event) => {
              if ((event.key === "ArrowDown" || event.key === "Enter") && shown.length > 0) {
                event.preventDefault();
                focusRow(0);
              }
            }}
          />
        </div>
      )}
      <button type="button" className="picker__new" onClick={onNew}>
        <span className="picker__plus" aria-hidden="true">
          <Icon name="plus" />
        </span>
        {t("playlist.new")}
      </button>
      {shown.length > 0 && (
        <div
          ref={scrollRef}
          className="picker"
          role="listbox"
          aria-label={t("nav.playlists")}
          aria-busy={busy || !complete}
          onKeyDown={onKeyDown}
        >
          <div className="virtual" style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => {
              const playlist = shown[item.index];
              if (!playlist) return null;
              const count = tn("tracks.count", playlist.trackCount);
              return (
                <div
                  key={item.key}
                  role="option"
                  data-index={item.index}
                  aria-label={`${playlist.name}, ${count}`}
                  aria-selected={false}
                  aria-posinset={item.index + 1}
                  aria-setsize={complete ? shown.length : -1}
                  tabIndex={item.index === active ? 0 : -1}
                  className="picker__option"
                  title={playlist.name}
                  style={{ transform: `translateY(${item.start}px)`, height: item.size }}
                  onFocus={() => setActive(item.index)}
                  onClick={() => onPick(playlist)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      if (!event.repeat) onPick(playlist);
                    }
                  }}
                >
                  <Cover seed={playlist.id} size="row" cover={playlist.cover} glyph="playlist" />
                  <span className="card__text">
                    <span className="card__title">{playlist.name}</span>
                    <span className="card__caption">{count}</span>
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
      <p className="dialog__note picker__status" role="status">
        {!complete && !failed && t("nav.loading")}
        {complete && all.length > 0 && shown.length === 0 && t("playlist.noMatch")}
      </p>
      {failed && (
        <div className="notice notice--error" role="alert">
          <Icon name="warning" />
          <p>{t("playlist.listFailed")}</p>
          <button
            type="button"
            className="button"
            onClick={() => {
              loadAll();
              // The button is gone until the answer comes.
              focusFirst.current();
            }}
          >
            {t("common.retry")}
          </button>
        </div>
      )}
    </>
  );
}
