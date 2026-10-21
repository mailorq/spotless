// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useState } from "react";
import { Preferences } from "./app/Preferences";
import { useShortcuts } from "./app/shortcuts";
import { applyTheme, useThemeStore } from "./app/theme";
import { TrackList } from "./features/library/TrackList";
import { PlayerBar } from "./features/player/PlayerBar";
import { QueuePanel } from "./features/queue/QueuePanel";
import { useLocaleStore, useT } from "./i18n";
import { useLibraryStore } from "./state/library";
import { connectPlayer } from "./state/player";

export function App() {
  const { t } = useT();
  const [queueOpen, setQueueOpen] = useState(true);
  useShortcuts();

  useEffect(() => {
    applyTheme(useThemeStore.getState().theme);
    document.documentElement.lang = useLocaleStore.getState().locale;
    let disconnect: (() => void) | undefined;
    let cancelled = false;
    connectPlayer()
      .then((stop) => {
        if (cancelled) {
          stop();
        } else {
          disconnect = stop;
        }
      })
      .catch(() => {});
    void useLibraryStore.getState().load();
    return () => {
      cancelled = true;
      disconnect?.();
    };
  }, []);

  return (
    <div className="shell">
      <header className="shell__header">
        <h1 className="shell__title">{t("app.title")}</h1>
        <Preferences />
      </header>
      <nav className="shell__nav" aria-label={t("nav.library")}>
        <span aria-current="page">{t("nav.library")}</span>
      </nav>
      <main className="shell__main">
        <h2>{t("library.title")}</h2>
        <TrackList />
      </main>
      {queueOpen && <QueuePanel />}
      <PlayerBar queueOpen={queueOpen} onToggleQueue={() => setQueueOpen((open) => !open)} />
    </div>
  );
}
