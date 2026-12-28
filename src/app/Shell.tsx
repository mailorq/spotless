// SPDX-License-Identifier: GPL-3.0-or-later
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import { ImportButton } from "../features/import/ImportButton";
import { ImportDialog } from "../features/import/ImportDialog";
import { LibraryPanel } from "../features/library/LibraryPanel";
import { PlayerBar } from "../features/player/PlayerBar";
import { PlaylistDialogs } from "../features/playlists/PlaylistDialogs";
import { QueuePanel } from "../features/queue/QueuePanel";
import { SearchField } from "../features/search/SearchField";
import { SettingsButton } from "../features/settings/SettingsButton";
import { ToolsDialog } from "../features/tools/ToolsDialog";
import { UpdateNotice } from "../features/updates/UpdateNotice";
import { useT } from "../i18n";
import { dragRegion } from "../ipc/window";
import { connectLibrary, useBrowseStore, viewKey } from "../state/browse";
import { connectImport } from "../state/import";
import { useLocationStore } from "../state/location";
import { usePanels } from "../state/panels";
import { connectPlayer, usePlayerStore } from "../state/player";
import { connectTools } from "../state/tools";
import { Brand } from "../ui/Brand";
import { Icon } from "../ui/Icon";
import { WindowButtons } from "../ui/WindowButtons";
import { Divider, usePanelWidths } from "./Divider";
import { type Layout, useLayout } from "./layout";
import { Notices } from "./Notices";
import { OpenView } from "./OpenView";
import { useShortcuts } from "./shortcuts";
import { lightStyle, useNowLight } from "./windowLight";

const CONNECTIONS = [connectPlayer, connectLibrary, connectImport, connectTools];

/** Follows the Rust side; a connection that resolves after the unmount is stopped at once. */
function useConnections() {
  useEffect(() => {
    let cancelled = false;
    const stops: Array<() => void> = [];
    for (const connect of CONNECTIONS) {
      connect()
        .then((stop) => (cancelled ? stop() : stops.push(stop)))
        .catch(() => {});
    }
    return () => {
      cancelled = true;
      stops.forEach((stop) => stop());
    };
  }, []);
}

function focusFirst(selector: string) {
  document.querySelector<HTMLElement>(selector)?.focus();
}

/** The main screen of an open library: header, panels, player and their dialogs. */
export function Shell() {
  const { t } = useT();
  const layout = useLayout();
  const queued = usePlayerStore(({ queue }) => queue !== null && (queue.current !== null || queue.upcomingTotal > 0));
  // A choice holds for the layout it was made in. Without one the queue is open where it has a
  // place of its own beside the list and something to show.
  const [queueChoice, setQueueChoice] = useState<{ open: boolean; layout: Layout } | null>(null);
  const queueOpen = queueChoice?.layout === layout ? queueChoice.open : layout === "wide" && queued;
  const [drawerChoice, setDrawerChoice] = useState(false);
  const drawerOpen = layout === "narrow" && drawerChoice;
  // The window decides about the covers where it has no room for more, the user where it has.
  const covers = usePanels((store) => store.covers);
  const collapsed = layout === "medium" || (layout === "wide" && covers);
  const shellRef = useRef<HTMLDivElement>(null);
  usePanelWidths(shellRef, layout === "wide", queueOpen);
  const focusAfterOpen = useRef<string | null>(null);
  const nowLight = useNowLight();
  useShortcuts();
  useConnections();

  // The first-run screen had the focus; it goes to the list rather than to the page.
  useEffect(() => {
    if (useLocationStore.getState().openedHere) document.getElementById("main")?.focus();
  }, []);

  useEffect(() => {
    if (focusAfterOpen.current) {
      focusFirst(focusAfterOpen.current);
      focusAfterOpen.current = null;
    }
  });

  // The panel covers the list in a narrow window, also when a new playlist opens behind it.
  useEffect(
    () =>
      useBrowseStore.subscribe(({ view }, before) => {
        if (viewKey(view) !== viewKey(before.view)) setDrawerChoice(false);
      }),
    [],
  );

  const toggleQueue = () => {
    if (!queueOpen && layout !== "wide") focusAfterOpen.current = "#queue-panel";
    setQueueChoice({ open: !queueOpen, layout });
  };
  const closeQueue = () => {
    setQueueChoice({ open: false, layout });
    focusFirst("#queue-toggle");
  };
  /** Closes what covers the list. */
  const uncover = () => {
    setDrawerChoice(false);
    if (layout !== "wide" && queueOpen) setQueueChoice({ open: false, layout });
  };
  const toggleDrawer = () => {
    if (!drawerOpen) focusAfterOpen.current = '#library-panel [role="option"][tabindex="0"]';
    setDrawerChoice(!drawerOpen);
  };
  const closeDrawer = () => {
    setDrawerChoice(false);
    focusFirst("#library-toggle");
  };
  const onPanelKey = (event: KeyboardEvent<HTMLElement>) => {
    if (drawerOpen && event.key === "Escape") {
      event.preventDefault();
      closeDrawer();
    }
  };

  return (
    <div
      ref={shellRef}
      className={collapsed ? "shell shell--covers" : "shell"}
      data-layout={layout}
      style={lightStyle("now", nowLight)}
    >
      <a
        className="skip-link"
        href="#main"
        onClick={(event) => {
          event.preventDefault();
          const first = document.querySelector<HTMLElement>(
            '#main [role="row"][tabindex="0"], #album-wall [tabindex="0"]',
          );
          (first ?? document.getElementById("main"))?.focus();
        }}
      >
        {t("app.skip")}
      </a>
      <header className="shell__header" {...dragRegion()}>
        {layout === "narrow" && (
          <button
            id="library-toggle"
            type="button"
            className="icon-button"
            aria-label={drawerOpen ? t("nav.close") : t("nav.open")}
            title={drawerOpen ? t("nav.close") : t("nav.open")}
            aria-expanded={drawerOpen}
            aria-controls="library-panel"
            onClick={toggleDrawer}
          >
            <Icon name="library" />
          </button>
        )}
        <h1 className={layout === "narrow" ? "visually-hidden" : "shell__title"}>
          <Brand markOnly={collapsed} />
        </h1>
        <SearchField onSearch={uncover} />
        <div className="shell__actions">
          <ImportButton compact={layout === "narrow"} />
          <SettingsButton />
        </div>
        <WindowButtons />
      </header>
      <UpdateNotice />
      <nav
        id="library-panel"
        className={drawerOpen ? "shell__nav shell__nav--open" : "shell__nav"}
        aria-label={t("nav.library")}
        inert={layout === "narrow" && !drawerOpen}
        onKeyDown={onPanelKey}
      >
        <LibraryPanel
          collapsed={collapsed}
          onNavigate={layout === "narrow" ? () => setDrawerChoice(false) : undefined}
        />
      </nav>
      {layout === "wide" && <Divider panel="library" queueOpen={queueOpen} />}
      {drawerOpen && <div className="scrim" aria-hidden="true" onClick={closeDrawer} />}
      <main id="main" className="shell__main" aria-labelledby="view-title empty-title" tabIndex={-1}>
        <OpenView />
      </main>
      {layout === "wide" && queueOpen && <Divider panel="queue" queueOpen />}
      {queueOpen && <QueuePanel onDismiss={layout === "wide" ? undefined : closeQueue} />}
      <PlayerBar queueOpen={queueOpen} onToggleQueue={toggleQueue} compact={layout === "narrow"} />
      <Notices />
      <PlaylistDialogs />
      {/* Before the import dialog: it has to close before that one opens over the page. */}
      <ToolsDialog />
      <ImportDialog />
    </div>
  );
}
