// SPDX-License-Identifier: GPL-3.0-or-later
import { type KeyboardEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useLayout } from "../../app/layout";
import { useT } from "../../i18n";
import type { TrackSummary } from "../../ipc/library";
import { player } from "../../ipc/player";
import { type ListedTrack, useTrackList, type View } from "../../state/browse";
import { usePlayerStore } from "../../state/player";
import { playView } from "../../state/playing";
import { selectOnly, useSelectionStore } from "../../state/selection";
import { Cover } from "../../ui/Cover";
import { Icon } from "../../ui/Icon";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";
import { DragChip, DropLine } from "./DragLayer";
import { listRows, rowKey } from "./listRows";
import { selectByKey, selectByMove } from "./rowSelection";
import { SelectionCount } from "./SelectionCount";
import { TrackDetails } from "./TrackDetails";
import { TrackMenu } from "./TrackMenu";
import { TrackRow } from "./TrackRow";
import { usePlaylistEditing } from "./usePlaylistEditing";
import { useRowDrag } from "./useRowDrag";

const ROW_REM = 3.5;
const DISC_REM = 2.5;
/** Rows before the end of what is loaded at which the next page is requested. */
const PREFETCH_ROWS = 60;

function ignore() {}

interface MenuState {
  x: number;
  y: number;
}

interface TrackGridProps {
  view: View;
  /** Number of tracks when it is known, loaded or not. */
  total: number | null;
}

/** The rows of the open view, which has at least one track. */
export function TrackGrid({ view, total }: TrackGridProps) {
  const { t } = useT();
  const layout = useLayout();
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
  const playlist = view.kind === "playlist" ? view.playlist.id : null;

  const rows = useMemo(() => listRows(view, tracks, complete), [view, tracks, complete]);
  const discRows = useMemo(() => rows.filter((row) => row.kind === "disc").length, [rows]);
  // The virtualizer measures every row again when these change, so they follow the rows only.
  const estimateSize = useCallback(
    (index: number) => (rows[index]?.kind === "disc" ? DISC_REM : ROW_REM) * rem,
    [rows, rem],
  );
  const getItemKey = useCallback(
    (index: number) => {
      const row = rows[index];
      return row ? rowKey(row) : index;
    },
    [rows],
  );
  const entryAt = (index: number) => {
    const row = rows[index];
    return row?.kind === "track" ? row.entry : undefined;
  };
  const { scrollRef, virtualizer, active, setActive, focusRow, ...virtualRows } = useVirtualRows({
    count: rows.length,
    estimateSize,
    getItemKey,
    focusable: (index) => rows[index]?.kind === "track",
    overscan: 10,
    onMove: (from, to, event) => {
      const [start, end] = [entryAt(from), entryAt(to)];
      if (start && end) selectByMove(start, end, event);
    },
  });
  const editing = usePlaylistEditing(playlist ?? "", focusRow);
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const focused = entryAt(active);
    if (focused && playlist !== null && editing.onKey(focused, event)) return;
    if (focused && selectByKey(focused, event)) return;
    virtualRows.onKeyDown(event);
  };

  const grabbed = useRef<ListedTrack | null>(null);
  const { dragging, slot, chipRef, onPointerDown } = useRowDrag({
    scrollRef,
    rowHeight: ROW_REM * rem,
    count: tracks.length,
    onStart: (index) => {
      const entry = entryAt(index);
      grabbed.current = entry ?? null;
      if (entry && !useSelectionStore.getState().ids.has(entry.id)) selectOnly(entry.id);
    },
    onDrop: (place) => {
      if (grabbed.current) editing.drop(place, grabbed.current);
    },
  });

  const end = virtualizer.range?.endIndex ?? 0;
  const loaded = tracks.length;
  useEffect(() => {
    if (!complete && !loading && error === null && end >= loaded - PREFETCH_ROWS) {
      void loadMore();
    }
  }, [end, loaded, complete, loading, error, loadMore]);

  const play = useCallback(
    (position: number) => {
      const row = useTrackList.getState().items[position];
      if (row) void playView(view, { position, trackId: row.track.id });
    },
    [view],
  );
  const toggle = useCallback(() => player.toggle().catch(ignore), []);
  const openMenu = useCallback(
    (id: string, rowIndex: number, x: number, y: number) => {
      setActive(rowIndex);
      if (!useSelectionStore.getState().ids.has(id)) selectOnly(id);
      setMenu({ x, y });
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

  let className = "tracks";
  if (showNumber) className += " tracks--numbered";
  if (dragging) className += " tracks--dragging";
  return (
    <>
      <div
        className={className}
        role="grid"
        aria-multiselectable="true"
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
              <SelectionCount />
            </span>
            <span role="columnheader" className="tracks__end" title={t("library.column.duration")}>
              <Icon name="clock" />
              <span className="visually-hidden">{t("library.column.duration")}</span>
            </span>
          </div>
        </div>
        <div
          ref={scrollRef}
          className="tracks__scroller"
          onKeyDown={onKeyDown}
          onPointerDown={playlist === null ? undefined : onPointerDown}
        >
          <div role="rowgroup" className="virtual" style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((item) => {
              const row = rows[item.index];
              if (!row) return null;
              if (row.kind === "track") {
                const { entry, position } = row;
                const { track } = entry;
                const number =
                  view.kind === "album" ? (track.trackNumber === null ? "" : String(track.trackNumber)) : String(position + 1);
                return (
                  <TrackRow
                    key={item.key}
                    entry={entry}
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
            {slot !== null && <DropLine slot={slot} rowHeight={ROW_REM * rem} />}
          </div>
        </div>
      </div>
      <p id="tracks-hint" className="visually-hidden">
        {t("library.hint")} {playlist !== null && t("library.playlistHint")}
      </p>
      {dragging && <DragChip ref={chipRef} />}
      {menu && (
        <TrackMenu
          view={view}
          x={menu.x}
          y={menu.y}
          onPlay={(id) => play(tracks.findIndex((row) => row.id === id))}
          onDetails={setDetails}
          onRemove={editing.remove}
          onClose={closeMenu}
        />
      )}
      <TrackDetails track={details} onClose={() => setDetails(null)} />
    </>
  );
}
