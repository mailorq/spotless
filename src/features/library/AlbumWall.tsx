// SPDX-License-Identifier: GPL-3.0-or-later
import { type CSSProperties, useCallback, useEffect, useLayoutEffect, useMemo } from "react";
import { useT } from "../../i18n";
import type { AlbumItem } from "../../ipc/library";
import { player } from "../../ipc/player";
import { useBrowseStore, type View, viewKey } from "../../state/browse";
import { keepPlace } from "../../state/leftView";
import { libraryProblem, useAlbums, useLibraryStore } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { playView, useQueueSource } from "../../state/playing";
import { openFromWall, useWallStore } from "../../state/wall";
import { moveCover } from "../../ui/flight";
import { AlbumTile, coverOf } from "./AlbumTile";
import { LibraryUnavailable, LoadFailed, Loading } from "./ListStates";
import { useLead } from "./useLead";
import { useWall } from "./useWall";

const WALL: View = { kind: "albums" };
/** Rows before the end of what is loaded at which the next page is requested. */
const PREFETCH_ROWS = 6;

function ignore() {}

/** The covers of all albums, in the order they were added. */
export function AlbumWall() {
  const albums = useAlbums((store) => store.items);
  const error = useAlbums((store) => store.error);
  const loadMore = useAlbums((store) => store.loadMore);
  const problem = libraryProblem(error);
  if (problem !== null) return <LibraryUnavailable problem={problem} />;
  const retry = () => void loadMore();
  if (albums.length === 0) return error === null ? <Loading /> : <LoadFailed onRetry={retry} />;
  return (
    <div className="view">
      <Wall albums={albums} />
      {error !== null && <LoadFailed onRetry={retry} />}
    </div>
  );
}

function Wall({ albums }: { albums: readonly AlbumItem[] }) {
  const { t, tn } = useT();
  const complete = useAlbums((store) => store.complete);
  const loading = useAlbums((store) => store.loading);
  const error = useAlbums((store) => store.error);
  const loadMore = useAlbums((store) => store.loadMore);
  const focus = useWallStore((store) => store.focus);
  const queuedFrom = useQueueSource((store) => store.key);
  const current = usePlayerStore((store) => store.state?.current?.trackId ?? null);
  const playing = usePlayerStore((store) => store.state?.status === "playing");
  const playingAlbum = useLibraryStore((store) => (current === null ? null : (store.byId.get(current)?.albumId ?? null)));

  const lead = useMemo(
    () => (
      <div className="view__header">
        <div className="view__text">
          <h2 id="view-title" className="view__title view__title--list">
            {t("nav.albums")}
          </h2>
          {complete && <p className="view__meta">{tn("albums.count", albums.length)}</p>}
        </div>
      </div>
    ),
    [t, tn, complete, albums.length],
  );
  const { leadRef, height: leadHeight } = useLead(lead);
  const ids = useMemo(() => albums.map((album) => album.id), [albums]);
  const { scrollRef, listRef, virtualizer, columns, tile, gap, rowHeight, active, setActive, focusActive, onKeyDown } = useWall({
    ids,
    margin: leadHeight,
    start: useBrowseStore.getState().start,
  });

  useEffect(() => {
    keepPlace(WALL, { offset: virtualizer.scrollOffset ?? 0, row: active });
  });
  // In the same commit, so that the cover that flies back finds its tile and the focus is never lost.
  useLayoutEffect(() => {
    if (!focus) return;
    useWallStore.setState({ focus: false });
    focusActive();
  }, [focus, focusActive]);

  const end = virtualizer.range?.endIndex ?? 0;
  const rows = Math.ceil(albums.length / columns);
  useEffect(() => {
    if (!complete && !loading && error === null && end >= rows - PREFETCH_ROWS) void loadMore();
  }, [end, rows, complete, loading, error, loadMore]);

  const open = useCallback((album: AlbumItem) => {
    moveCover(
      () => {
        openFromWall(album);
        // The tile leaves the page together with the wall.
        document.getElementById("main")?.focus();
      },
      () => coverOf(album.id),
    );
  }, []);
  const play = useCallback((album: AlbumItem, queued: boolean) => {
    if (queued) player.toggle().catch(ignore);
    else void playView({ kind: "album", album }, null);
  }, []);

  return (
    <div className="view__body" style={{ "--lead-height": `${leadHeight}px` } as CSSProperties}>
      <div ref={scrollRef} className="view__scroller">
        <div ref={leadRef} className="view__lead">
          {lead}
        </div>
        <div className="wall">
          <ul
            ref={listRef}
            id="album-wall"
            // A list without markers is no list to some screen readers unless it says so.
            role="list"
            className="virtual"
            style={
              {
                height: virtualizer.getTotalSize(),
                "--tile": `${tile}px`,
                "--tile-gap": `${gap}px`,
                "--tile-row": `${rowHeight}px`,
              } as CSSProperties
            }
            aria-labelledby="view-title"
            aria-describedby="wall-hint"
            aria-busy={loading}
            onKeyDown={onKeyDown}
          >
            {virtualizer.getVirtualItems().flatMap((row) =>
              albums.slice(row.index * columns, (row.index + 1) * columns).map((album, column) => {
                const index = row.index * columns + column;
                const isCurrent = album.id === playingAlbum;
                const queued = isCurrent && queuedFrom === viewKey({ kind: "album", album });
                return (
                  <AlbumTile
                    key={album.id}
                    album={album}
                    index={index}
                    setSize={complete ? albums.length : -1}
                    current={isCurrent}
                    queued={queued}
                    playing={queued && playing}
                    tabStop={index === active}
                    column={column}
                    row={row.index}
                    onFocus={setActive}
                    onOpen={open}
                    onPlay={play}
                  />
                );
              }),
            )}
          </ul>
        </div>
      </div>
      <p id="wall-hint" className="visually-hidden">
        {t("wall.hint")}
      </p>
    </div>
  );
}
