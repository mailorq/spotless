// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback, useEffect, useMemo, useState } from "react";
import { useLayout } from "../../app/layout";
import { useT } from "../../i18n";
import type { MessageKey } from "../../i18n/messages";
import type { TrackSummary } from "../../ipc/library";
import { MAX_QUEUE, player } from "../../ipc/player";
import { albumOf, useBrowseStore, useTrackList, type View, viewKey } from "../../state/browse";
import { useImportStore } from "../../state/import";
import { type LibraryProblem, libraryProblem } from "../../state/library";
import { usePlayerStore } from "../../state/player";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { Menu, type MenuItem } from "../../ui/Menu";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";
import { TrackDetails } from "./TrackDetails";
import { TrackRow } from "./TrackRow";
import { ViewHeader } from "./ViewHeader";

export type ListRow =
  | { kind: "track"; track: TrackSummary; position: number }
  | { kind: "disc"; disc: number }
  | { kind: "pending"; slot: number };

/** The number of tracks the open album or artist has, when the list does not know it yet. */
function expected(view: View): number | null {
  if (view.kind === "album") return view.album.trackCount;
  if (view.kind === "artist") return view.artist.trackCount;
  return null;
}

/**
 * Tracks with a disc heading before each disc of an album that has several, then one
 * placeholder per track not loaded yet (or a single one when the total is unknown).
 */
export function listRows(view: View, tracks: TrackSummary[], complete: boolean): ListRow[] {
  const discOf = (track: TrackSummary) => track.discNumber ?? 1;
  const first = tracks[0];
  const discs = view.kind === "album" && first !== undefined && tracks.some((track) => discOf(track) !== discOf(first));
  const rows: ListRow[] = [];
  let disc: number | null = null;
  tracks.forEach((track, position) => {
    if (discs && discOf(track) !== disc) {
      disc = discOf(track);
      rows.push({ kind: "disc", disc });
    }
    rows.push({ kind: "track", track, position });
  });
  if (!complete) {
    const total = expected(view);
    const missing = total !== null && total > tracks.length ? total - tracks.length : 1;
    for (let slot = 0; slot < missing; slot += 1) rows.push({ kind: "pending", slot });
  }
  return rows;
}

function rowKey(row: ListRow): string {
  switch (row.kind) {
    case "track":
      return row.track.id;
    case "disc":
      return `disc:${row.disc}`;
    case "pending":
      return `pending:${row.slot}`;
  }
}

const UNAVAILABLE_MESSAGE: Record<LibraryProblem, MessageKey> = {
  locked: "library.locked",
  tooNew: "library.tooNew",
  other: "library.unavailable",
};

const ROW_REM = 3.5;
const DISC_REM = 2.5;
/** Rows before the end of what is loaded at which the next page is requested. */
const PREFETCH_ROWS = 60;

/** Plays the list from `position`; a list longer than the queue is cut to a window that starts there. */
export function playFrom(tracks: readonly TrackSummary[], position: number): Promise<void> {
  const start = Math.max(0, Math.min(position, tracks.length - MAX_QUEUE));
  const ids = tracks.slice(start, start + MAX_QUEUE).map((track) => track.id);
  return player.playTracks(ids, position - start);
}

function ignore() {}

interface MenuState {
  position: number;
  x: number;
  y: number;
}

/** Each view starts at its top with the first row as the tab stop. */
export function TrackList() {
  const view = useBrowseStore((store) => store.view);
  return <ViewTracks key={viewKey(view)} view={view} />;
}

function ViewTracks({ view }: { view: View }) {
  const { t } = useT();
  const layout = useLayout();
  const openView = useBrowseStore((store) => store.open);
  const tracks = useTrackList((store) => store.items);
  const complete = useTrackList((store) => store.complete);
  const loading = useTrackList((store) => store.loading);
  const error = useTrackList((store) => store.error);
  const loadMore = useTrackList((store) => store.loadMore);
  const currentId = usePlayerStore((store) => store.state?.current?.trackId ?? null);
  const playing = usePlayerStore((store) => store.state?.status === "playing");
  const [rem] = useState(() => remToPx(1));
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [details, setDetails] = useState<TrackSummary | null>(null);
  const showNumber = layout === "wide";

  const rows = useMemo(() => listRows(view, tracks, complete), [view, tracks, complete]);
  const discRows = useMemo(() => rows.filter((row) => row.kind === "disc").length, [rows]);
  const { scrollRef, virtualizer, active, setActive, onKeyDown } = useVirtualRows({
    count: rows.length,
    estimateSize: (index) => (rows[index]?.kind === "disc" ? DISC_REM : ROW_REM) * rem,
    getItemKey: (index) => {
      const row = rows[index];
      return row ? rowKey(row) : index;
    },
    focusable: (index) => rows[index]?.kind === "track",
    overscan: 10,
  });

  const end = virtualizer.range?.endIndex ?? 0;
  const loaded = tracks.length;
  useEffect(() => {
    if (!complete && !loading && error === null && end >= loaded - PREFETCH_ROWS) {
      void loadMore();
    }
  }, [end, loaded, complete, loading, error, loadMore]);

  const play = useCallback((position: number) => playFrom(tracks, position).catch(ignore), [tracks]);
  const toggle = useCallback(() => player.toggle().catch(ignore), []);
  const openMenu = useCallback(
    (position: number, rowIndex: number, x: number, y: number) => {
      setActive(rowIndex);
      setMenu({ position, x, y });
    },
    [setActive],
  );
  const closeMenu = useCallback(
    (restoreFocus: boolean) => {
      setMenu(null);
      if (restoreFocus) {
        scrollRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.focus({ preventScroll: true });
      }
    },
    [active, scrollRef],
  );

  const problem = libraryProblem(error);
  if (problem !== null) {
    return (
      <p className="state error-text" role="alert">
        {t(UNAVAILABLE_MESSAGE[problem])}
      </p>
    );
  }
  const firstPage =
    error === null ? (
      <p className="state" role="status">
        {t("library.loading")}
      </p>
    ) : (
      <LoadFailed onRetry={() => void loadMore()} />
    );
  if (view.kind === "all" && tracks.length === 0) {
    return complete ? <EmptyLibrary /> : firstPage;
  }

  const menuTrack = menu ? tracks[menu.position] : undefined;
  const menuItems = (track: TrackSummary, position: number): MenuItem[] => {
    const items: MenuItem[] = [
      { key: "play", label: t("menu.play"), onSelect: () => void play(position) },
      { key: "next", label: t("menu.playNext"), onSelect: () => player.playNext([track.id]).catch(ignore) },
      { key: "queue", label: t("menu.enqueue"), onSelect: () => player.enqueue([track.id]).catch(ignore) },
    ];
    const album = albumOf(track);
    if (album && !(view.kind === "album" && view.album.id === album.id)) {
      items.push({ key: "album", label: t("menu.album"), onSelect: () => openView({ kind: "album", album }) });
    }
    items.push({ key: "details", label: t("menu.details"), onSelect: () => setDetails(track) });
    return items;
  };

  const total = complete ? tracks.length : expected(view);

  return (
    <section className="view" aria-labelledby="view-title">
      <ViewHeader view={view} count={total} onPlay={tracks.length > 0 ? () => void play(0) : null} />
      {tracks.length === 0 && !complete && firstPage}
      {tracks.length === 0 && complete && <p className="state">{t("library.viewEmpty")}</p>}
      {tracks.length > 0 && (
        <div
          className={showNumber ? "tracks tracks--numbered" : "tracks"}
          role="grid"
          aria-labelledby="view-title"
          aria-describedby="tracks-hint"
          aria-rowcount={total === null ? -1 : total + discRows + 1}
          aria-colcount={showNumber ? 3 : 2}
          aria-busy={loading}
        >
          <div role="rowgroup" className="tracks__head">
            <div role="row" aria-rowindex={1} className="tracks__row tracks__row--head">
              {showNumber && (
                <span role="columnheader" className="tracks__number">
                  <span aria-hidden="true">#</span>
                  <span className="visually-hidden">{t("library.column.number")}</span>
                </span>
              )}
              <span role="columnheader" className="tracks__main">
                {t("library.column.title")}
              </span>
              <span role="columnheader" className="tracks__end" title={t("library.column.duration")}>
                <Icon name="clock" />
                <span className="visually-hidden">{t("library.column.duration")}</span>
              </span>
            </div>
          </div>
          <div ref={scrollRef} className="tracks__scroller" onKeyDown={onKeyDown}>
            <div role="rowgroup" className="virtual" style={{ height: virtualizer.getTotalSize() }}>
              {virtualizer.getVirtualItems().map((item) => {
                const row = rows[item.index];
                if (!row) return null;
                if (row.kind === "track") {
                  const { track, position } = row;
                  const number =
                    view.kind === "album" ? (track.trackNumber === null ? "" : String(track.trackNumber)) : String(position + 1);
                  return (
                    <TrackRow
                      key={item.key}
                      track={track}
                      rowIndex={item.index}
                      position={position}
                      number={showNumber ? number : null}
                      current={track.id === currentId}
                      playing={playing}
                      tabStop={item.index === active}
                      start={item.start}
                      size={item.size}
                      onPlay={play}
                      onToggle={toggle}
                      onMenu={openMenu}
                      onFocusRow={setActive}
                    />
                  );
                }
                const style = { transform: `translateY(${item.start}px)`, height: item.size };
                if (row.kind === "disc") {
                  return (
                    <div key={item.key} role="row" aria-rowindex={item.index + 2} className="tracks__disc" style={style}>
                      <span role="rowheader" aria-colspan={showNumber ? 3 : 2}>
                        <Icon name="disc" />
                        {t("library.disc", { number: row.disc })}
                      </span>
                    </div>
                  );
                }
                return (
                  <div key={item.key} className="tracks__pending" style={style} aria-hidden="true">
                    <Cover seed="pending" size="row" />
                    <span className="tracks__skeleton" />
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}
      {error !== null && tracks.length > 0 && <LoadFailed onRetry={() => void loadMore()} />}
      <p id="tracks-hint" className="visually-hidden">
        {t("library.hint")}
      </p>
      {menu && menuTrack && (
        <Menu
          label={t("menu.label", { title: menuTrack.title })}
          items={menuItems(menuTrack, menu.position)}
          x={menu.x}
          y={menu.y}
          onClose={closeMenu}
        />
      )}
      <TrackDetails track={details} onClose={() => setDetails(null)} />
    </section>
  );
}

function LoadFailed({ onRetry }: { onRetry: () => void }) {
  const { t } = useT();
  return (
    <div className="state" role="alert">
      <p className="error-text">{t("library.failed")}</p>
      <button type="button" className="button" onClick={onRetry}>
        {t("common.retry")}
      </button>
    </div>
  );
}

/** First run and every later start with nothing imported: the way in is the import. */
function EmptyLibrary() {
  const { t } = useT();
  const show = useImportStore((store) => store.show);
  return (
    <section className="empty" aria-labelledby="empty-title">
      <span className="empty__art" aria-hidden="true">
        <Icon name="folder" />
      </span>
      <h2 id="empty-title" className="empty__title">
        {t("library.empty")}
      </h2>
      <p className="empty__text">{t("library.emptyHint")}</p>
      <button type="button" className="button button--primary" onClick={show}>
        <Icon name="folder" />
        {t("import.open")}
      </button>
    </section>
  );
}
