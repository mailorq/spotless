// SPDX-License-Identifier: GPL-3.0-or-later
import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from "react";
import { useT } from "../../i18n";
import type { TrackSummary } from "../../ipc/library";
import { player } from "../../ipc/player";
import { type ListedTrack, useBrowseStore, useTrackList, type TrackView } from "../../state/browse";
import { keepPlace } from "../../state/leftView";
import { playView } from "../../state/playing";
import { selectOnly, settleSelection, useSelectionStore } from "../../state/selection";
import { hasCommand } from "../../ui/keys";
import { useRoomFor } from "../../ui/useRoomFor";
import { remToPx, useVirtualRows } from "../../ui/useVirtualRows";
import { DragChip, DropLine } from "./DragLayer";
import { listRows, rowKey } from "./listRows";
import { selectByKey, selectByMove } from "./rowSelection";
import { TrackDetails } from "./TrackDetails";
import { TrackHead } from "./TrackHead";
import { TrackMenu } from "./TrackMenu";
import { TrackRows } from "./TrackRows";
import { useLead } from "./useLead";
import { usePlaylistEditing } from "./usePlaylistEditing";
import { useRowDrag } from "./useRowDrag";

const ROW_REM = 3.5;
/** The rows of an album have no covers. */
const ALBUM_ROW_REM = 3;
const DISC_REM = 2.5;
const HEAD_REM = 2.25;
/** Narrower lists have no numbers, except for those of an album. */
const NUMBERS_FROM_REM = 32;
/** Rows before the end of what is loaded at which the next page is requested. */
const PREFETCH_ROWS = 60;

function ignore() {}

/** The menu and a drag act on the selection when they start on one of its rows, else on that row. */
function selectForAction(id: string) {
  if (useSelectionStore.getState().ids.has(id)) settleSelection();
  else selectOnly(id);
}

interface MenuState {
  x: number;
  y: number;
}

export interface TrackGridHandle {
  focusFirst: () => void;
  /** Focuses the row that takes the tab stop, wherever it is, without scrolling to it. */
  focusActive: () => void;
}

interface TrackGridProps {
  view: TrackView;
  /** Number of tracks when it is known, loaded or not. */
  total: number | null;
  /** Scrolls away above the rows, while the column headings stay. */
  lead: ReactNode;
  /** Takes the place of the rows while there are none. */
  instead?: ReactNode;
  /** Takes the focus when the arrow key leaves the first row upwards. */
  onLeaveTop?: () => void;
  ref?: Ref<TrackGridHandle>;
}

/** The rows of the open view, in one scroller with what is above them. */
export function TrackGrid({ view, total, lead, instead, onLeaveTop, ref }: TrackGridProps) {
  const { t } = useT();
  const { ref: roomRef, room: roomForNumbers } = useRoomFor(NUMBERS_FROM_REM);
  const tracks = useTrackList((store) => store.items);
  const complete = useTrackList((store) => store.complete);
  const loading = useTrackList((store) => store.loading);
  const error = useTrackList((store) => store.error);
  const loadMore = useTrackList((store) => store.loadMore);
  const [rem] = useState(() => remToPx(1));
  const [start] = useState(() => useBrowseStore.getState().start);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [details, setDetails] = useState<TrackSummary | null>(null);
  const album = view.kind === "album";
  const showNumber = album || roomForNumbers;
  const rowHeight = (album ? ALBUM_ROW_REM : ROW_REM) * rem;
  const playlist = view.kind === "playlist" ? view.playlist.id : null;

  const rows = useMemo(() => listRows(view, tracks, complete), [view, tracks, complete]);
  const discRows = useMemo(() => rows.filter((row) => row.kind === "disc").length, [rows]);
  // The virtualizer measures every row again when these change, so they follow the rows only.
  const estimateSize = useCallback(
    (index: number) => (rows[index]?.kind === "disc" ? DISC_REM * rem : rowHeight),
    [rows, rem, rowHeight],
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
  const { leadRef, height: leadHeight } = useLead(lead);
  const headHeight = HEAD_REM * rem;
  const margin = leadHeight + headHeight;
  const { scrollRef, virtualizer, active, setActive, focusRow, focusActive, ...virtualRows } = useVirtualRows({
    count: rows.length,
    estimateSize,
    getItemKey,
    focusable: (index) => rows[index]?.kind === "track",
    overscan: 10,
    start,
    margin,
    cover: headHeight,
    onMove: (from, to, event) => {
      const [start, end] = [entryAt(from), entryAt(to)];
      if (start && end) selectByMove(start, end, event);
    },
  });
  // Scrolling renders when other rows come in sight and when it ends.
  useEffect(() => {
    if (active >= 0) keepPlace(view, { offset: virtualizer.scrollOffset ?? 0, row: active });
  });
  const editing = usePlaylistEditing(playlist ?? "", focusRow);
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const plain = !hasCommand(event) && !event.shiftKey && !event.altKey;
    if (onLeaveTop && plain && event.key === "ArrowUp" && active === 0) {
      event.preventDefault();
      onLeaveTop();
      return;
    }
    const focused = entryAt(active);
    if (focused && playlist !== null && editing.onKey(focused, event)) return;
    if (focused && selectByKey(focused, event)) return;
    virtualRows.onKeyDown(event);
  };

  const rowsRef = useRef<HTMLDivElement>(null);
  const grabbed = useRef<ListedTrack | null>(null);
  const { dragging, slot, chipRef, onPointerDown } = useRowDrag({
    scrollRef,
    rowsRef,
    cover: headHeight,
    rowHeight,
    count: tracks.length,
    onStart: (index) => {
      const entry = entryAt(index);
      grabbed.current = entry ?? null;
      if (entry) selectForAction(entry.id);
    },
    onDrop: (place) => {
      if (grabbed.current) editing.drop(place, grabbed.current);
    },
  });

  const end = virtualizer.range?.endIndex ?? 0;
  const loaded = tracks.length;
  useEffect(() => {
    if (loaded > 0 && !complete && !loading && error === null && end >= loaded - PREFETCH_ROWS) {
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
      selectForAction(id);
      setMenu({ x, y });
    },
    [setActive],
  );
  const closeMenu = useCallback(
    (restoreFocus: boolean) => {
      setMenu(null);
      if (restoreFocus) focusActive();
    },
    [focusActive],
  );
  useImperativeHandle(ref, () => ({ focusFirst: () => focusRow(0), focusActive }), [focusRow, focusActive]);

  let className = "tracks";
  if (showNumber) className += " tracks--numbered";
  if (dragging) className += " tracks--dragging";
  return (
    <>
      <div ref={roomRef} className="view__body" style={{ "--lead-height": `${leadHeight}px` } as CSSProperties}>
        <div ref={scrollRef} className="view__scroller">
          <div ref={leadRef} className="view__lead">
            {lead}
          </div>
          {tracks.length === 0 ? (
            instead
          ) : (
            <div
              className={className}
              role="grid"
              aria-multiselectable="true"
              aria-labelledby="view-title"
              aria-describedby="tracks-hint"
              aria-rowcount={total === null ? -1 : total + discRows + 1}
              aria-colcount={showNumber ? 3 : 2}
              aria-busy={loading}
              onKeyDown={onKeyDown}
              onPointerDown={playlist === null ? undefined : onPointerDown}
            >
              <TrackHead showNumber={showNumber} />
              <TrackRows
                ref={rowsRef}
                rows={rows}
                items={virtualizer.getVirtualItems()}
                height={virtualizer.getTotalSize()}
                margin={margin}
                numbers={album ? "tag" : showNumber ? "position" : null}
                albumArtist={album ? view.album.artist : undefined}
                active={active}
                onPlay={play}
                onToggle={toggle}
                onMenu={openMenu}
                onFocusRow={setActive}
              >
                {slot !== null && <DropLine slot={slot} rowHeight={rowHeight} />}
              </TrackRows>
            </div>
          )}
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
