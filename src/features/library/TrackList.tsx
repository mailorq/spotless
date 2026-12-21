// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback } from "react";
import { useT } from "../../i18n";
import type { TrackSummary } from "../../ipc/library";
import { MAX_QUEUE, player } from "../../ipc/player";
import { useBrowseStore, useTrackList, type View, viewKey } from "../../state/browse";
import { libraryProblem } from "../../state/library";
import { expectedTracks } from "./listRows";
import { EmptyLibrary, LibraryUnavailable, LoadFailed, Loading } from "./ListStates";
import { TrackGrid } from "./TrackGrid";
import { ViewHeader } from "./ViewHeader";

/** Plays the list from `position`; a list longer than the queue is cut to a window that starts there. */
export function playFrom(tracks: readonly TrackSummary[], position: number): Promise<void> {
  const start = Math.max(0, Math.min(position, tracks.length - MAX_QUEUE));
  const ids = tracks.slice(start, start + MAX_QUEUE).map((track) => track.id);
  return player.playTracks(ids, position - start);
}

function ignore() {}

/** Each view starts at its top with the first row as the tab stop. */
export function TrackList() {
  const view = useBrowseStore((store) => store.view);
  return <ViewTracks key={viewKey(view)} view={view} />;
}

function ViewTracks({ view }: { view: View }) {
  const { t } = useT();
  const tracks = useTrackList((store) => store.items);
  const complete = useTrackList((store) => store.complete);
  const error = useTrackList((store) => store.error);
  const loadMore = useTrackList((store) => store.loadMore);
  const play = useCallback((position: number) => void playFrom(tracks, position).catch(ignore), [tracks]);

  const problem = libraryProblem(error);
  if (problem !== null) return <LibraryUnavailable problem={problem} />;
  const empty = tracks.length === 0;
  const retry = () => void loadMore();
  const firstPage = error === null ? <Loading /> : <LoadFailed onRetry={retry} />;
  if (view.kind === "all" && empty) return complete ? <EmptyLibrary /> : firstPage;
  const total = complete ? tracks.length : expectedTracks(view);

  return (
    <section className="view" aria-labelledby="view-title">
      <ViewHeader view={view} count={total} onPlay={empty ? null : () => play(0)} />
      {empty && !complete && firstPage}
      {empty && complete && <p className="state">{t("library.viewEmpty")}</p>}
      {!empty && <TrackGrid view={view} total={total} onPlay={play} />}
      {error !== null && !empty && <LoadFailed onRetry={retry} />}
    </section>
  );
}
