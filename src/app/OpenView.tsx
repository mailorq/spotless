// SPDX-License-Identifier: GPL-3.0-or-later
import { TrackList } from "../features/library/TrackList";
import { SearchView } from "../features/search/SearchView";
import { useBrowseStore, viewKey } from "../state/browse";

/** What the middle of the window shows. The results of every search are a view of their own. */
export function OpenView() {
  const view = useBrowseStore((store) => store.view);
  return view.kind === "search" ? <SearchView key={viewKey(view)} view={view} /> : <TrackList />;
}
