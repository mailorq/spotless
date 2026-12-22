// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef } from "react";
import { useT } from "../../i18n";
import type { SearchResults } from "../../ipc/library";
import { useTrackList, type View } from "../../state/browse";
import { libraryProblem } from "../../state/library";
import { playView } from "../../state/playing";
import { retrySearch, useSearchStore } from "../../state/search";
import { Icon } from "../../ui/Icon";
import { EmptyLibrary, LibraryUnavailable, LoadFailed } from "../library/ListStates";
import { TrackGrid, type TrackGridHandle } from "../library/TrackGrid";
import { useRestingAnnouncement } from "../library/useRestingAnnouncement";
import { ViewHeader } from "../library/ViewHeader";
import { FoundCards, type FoundCardsHandle } from "./FoundCards";
import { focusSearchField } from "./SearchField";

type SearchedView = Extract<View, { kind: "search" }>;

function NothingFound({ query }: { query: string }) {
  const { t } = useT();
  const title = t("search.nothing", { query });
  return (
    <section className="empty" aria-labelledby="empty-title">
      <span className="empty__art" aria-hidden="true">
        <Icon name="search" />
      </span>
      <h2 id="empty-title" className="empty__title found__nothing" title={title}>
        {title}
      </h2>
      <p className="empty__text">{t("search.nothingHint")}</p>
    </section>
  );
}

/** "12 tracks, 2 albums, 1 playlist": only what there is. */
function useCounts(): (found: SearchResults) => string {
  const { tn, locale } = useT();
  return ({ trackCount, albums, artists, playlists }) => {
    const counts = (
      [
        ["tracks.count", trackCount],
        ["albums.count", albums.total],
        ["artists.count", artists.total],
        ["playlists.count", playlists.total],
      ] as const
    ).flatMap(([key, count]) => (count > 0 ? [tn(key, count)] : []));
    return new Intl.ListFormat(locale, { type: "unit" }).format(counts);
  };
}

/** The focus goes to the page when the element that had it is gone, from the results or with the view before them. */
function useKeptFocus() {
  const focused = useRef<Element | null>(null);
  useEffect(() => {
    if (document.activeElement === document.body) document.getElementById("main")?.focus();
  }, []);
  useEffect(() => {
    if (focused.current?.isConnected === false && document.activeElement === document.body) {
      document.getElementById("main")?.focus();
    }
  });
  return (element: Element) => {
    focused.current = element;
  };
}

/** What a search found: the cards and the tracks, in one scroller so that neither takes the other's room. */
export function SearchView({ view }: { view: SearchedView }) {
  const { t } = useT();
  const results = useSearchStore((store) => store.results);
  const opened = useSearchStore((store) => store.opened);
  const focus = useSearchStore((store) => store.focus);
  const tracks = useTrackList((store) => store.items);
  const complete = useTrackList((store) => store.complete);
  const listError = useTrackList((store) => store.error);
  const loadMore = useTrackList((store) => store.loadMore);
  const cardsRef = useRef<FoundCardsHandle>(null);
  const gridRef = useRef<TrackGridHandle>(null);
  const countsOf = useCounts();
  const keepFocus = useKeptFocus();

  const found = results?.found ?? null;
  const nothing =
    found !== null &&
    tracks.length === 0 &&
    found.trackCount + found.albums.total + found.artists.total + found.playlists.total === 0;
  let said = "";
  if (nothing) said = results?.libraryEmpty ? t("library.empty") : t("search.nothing", { query: view.query });
  else if (found) said = t("search.found", { list: countsOf(found) });
  useRestingAnnouncement(said);

  useEffect(() => {
    if (focus === null) return;
    useSearchStore.setState({ focus: null });
    if (focus === "first") {
      if (!cardsRef.current?.focusFirst()) gridRef.current?.focusFirst();
    } else if (!cardsRef.current?.focusOpened()) {
      if (gridRef.current) gridRef.current.focusActive();
      else document.getElementById("main")?.focus();
    }
  }, [focus]);

  const error = results?.error ?? null;
  const problem = libraryProblem(error ?? listError);
  if (problem !== null) return <LibraryUnavailable problem={problem} />;
  const failed = error !== null || listError !== null;
  if (nothing && !failed) return results?.libraryEmpty ? <EmptyLibrary /> : <NothingFound query={view.query} />;

  const retry = () => {
    if (error !== null) retrySearch();
    if (listError !== null) void loadMore();
    // The button is gone until the answer comes.
    document.getElementById("main")?.focus();
  };
  const total = found === null ? null : complete ? tracks.length : view.trackCount;
  const lead = (
    <>
      <ViewHeader view={view} count={total} onPlay={tracks.length === 0 ? null : () => void playView(view, null)} />
      {found && results && (
        <FoundCards
          ref={cardsRef}
          found={found}
          expanded={results.expanded}
          opened={opened}
          onLeaveTop={() => focusSearchField()}
          onLeaveBottom={() => gridRef.current?.focusFirst()}
        />
      )}
      {found === null && failed && <LoadFailed message="search.failed" onRetry={retry} />}
      {found === null && !failed && (
        <p className="state" role="status">
          {t("search.loading")}
        </p>
      )}
    </>
  );

  return (
    <section className="view" aria-labelledby="view-title" onFocus={(event) => keepFocus(event.target)}>
      {tracks.length > 0 ? (
        <TrackGrid
          ref={gridRef}
          view={view}
          total={total}
          lead={lead}
          onLeaveTop={() => {
            if (!cardsRef.current?.focusLast()) focusSearchField();
          }}
        />
      ) : (
        <div className="view__scroller">{lead}</div>
      )}
      {found !== null && failed && (
        <LoadFailed message={error === null ? undefined : "search.incomplete"} onRetry={retry} />
      )}
    </section>
  );
}
