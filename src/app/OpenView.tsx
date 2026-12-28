// SPDX-License-Identifier: GPL-3.0-or-later
import { memo } from "react";
import { AlbumWall } from "../features/library/AlbumWall";
import { TrackList } from "../features/library/TrackList";
import { SearchView } from "../features/search/SearchView";
import { useBrowseStore, viewKey } from "../state/browse";
import { lightStyle, useViewLight } from "./windowLight";

/**
 * What the middle of the window shows. The results of every search are a view of their own. It does
 * not render with the shell, which changes in the middle of a drag of its dividers.
 */
export const OpenView = memo(function OpenView() {
  const view = useBrowseStore((store) => store.view);
  const light = useViewLight(view);
  return (
    <div className="open-view" style={lightStyle("view", light)}>
      {view.kind === "albums" && <AlbumWall />}
      {view.kind === "search" && <SearchView key={viewKey(view)} view={view} />}
      {view.kind !== "albums" && view.kind !== "search" && <TrackList />}
    </div>
  );
});
