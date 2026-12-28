// SPDX-License-Identifier: GPL-3.0-or-later
import type { ReactNode } from "react";
import { useT } from "../../i18n";
import { useBrowseStore, useTrackList, type TrackView, viewKey } from "../../state/browse";
import { libraryProblem } from "../../state/library";
import { playView } from "../../state/playing";
import { expectedTracks } from "./listRows";
import { EmptyLibrary, EmptyPlaylist, LibraryUnavailable, LoadFailed, Loading } from "./ListStates";
import { TrackGrid } from "./TrackGrid";
import { ViewHeader } from "./ViewHeader";

/** Each view starts at its top with the first row as the tab stop. */
export function TrackList() {
  const view = useBrowseStore((store) => store.view);
  return view.kind === "albums" ? null : <ViewTracks key={viewKey(view)} view={view} />;
}

function ViewTracks({ view }: { view: TrackView }) {
  const { t } = useT();
  const tracks = useTrackList((store) => store.items);
  const complete = useTrackList((store) => store.complete);
  const error = useTrackList((store) => store.error);
  const loadMore = useTrackList((store) => store.loadMore);

  const problem = libraryProblem(error);
  if (problem !== null) return <LibraryUnavailable problem={problem} />;
  const empty = tracks.length === 0;
  const retry = () => void loadMore();
  /** After a failed refresh a list without rows is not known to be empty. */
  const known = complete && error === null;
  const firstPage = error === null ? <Loading /> : <LoadFailed onRetry={retry} />;
  if (view.kind === "all" && empty) return known ? <EmptyLibrary /> : firstPage;
  const total = complete ? tracks.length : expectedTracks(view);
  let instead: ReactNode = null;
  if (empty && !known) instead = firstPage;
  else if (empty) instead = view.kind === "playlist" ? <EmptyPlaylist /> : <p className="state">{t("library.viewEmpty")}</p>;

  return (
    <div className="view">
      <TrackGrid
        view={view}
        total={total}
        lead={<ViewHeader view={view} count={total} onPlay={empty ? null : () => void playView(view, null)} />}
        instead={instead}
      />
      {error !== null && !empty && <LoadFailed onRetry={retry} />}
    </div>
  );
}
