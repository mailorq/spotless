// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";
import { Guard } from "./app/Guard";
import { useKeptFocus } from "./app/keptFocus";
import { useNoPinch } from "./app/noPinch";
import { Shell } from "./app/Shell";
import { applyTheme, useThemeStore } from "./app/theme";
import { TitleBar } from "./app/TitleBar";
import { FirstRun } from "./features/setup/FirstRun";
import { UpdateDialog } from "./features/updates/UpdateDialog";
import { UpdateAnnouncement, UpdateNotice } from "./features/updates/UpdateNotice";
import { useLocaleStore, useT } from "./i18n";
import { useLocationStore } from "./state/location";
import { connectUpdates } from "./state/updates";
import { connectWindow } from "./state/window";

/** A quiet screen for the moment before the Rust side says where the library is. */
function Starting() {
  const { t } = useT();
  return (
    <p className="visually-hidden" role="status">
      {t("setup.loading")}
    </p>
  );
}

/**
 * Asks where the library is. The main screen, and with it every connection to the library,
 * the player, the import and ffmpeg, starts only once a library is open. Updates need no library
 * and are offered on every screen.
 */
export function App() {
  const location = useLocationStore((store) => store.location);
  const loadError = useLocationStore((store) => store.loadError);
  useKeptFocus();
  useNoPinch();

  useEffect(() => {
    applyTheme(useThemeStore.getState().theme);
    document.documentElement.lang = useLocaleStore.getState().locale;
    void useLocationStore.getState().load();
    const connected = connectWindow();
    const updates = connectUpdates().catch(() => () => {});
    return () => {
      void connected.then((stop) => stop());
      void updates.then((stop) => stop());
    };
  }, []);

  return (
    <Guard>
      {location?.state === "open" ? (
        <Shell />
      ) : (
        <div className="screen">
          <TitleBar />
          {location === null && loadError === null ? (
            <Starting />
          ) : (
            <>
              <UpdateNotice />
              <FirstRun />
            </>
          )}
        </div>
      )}
      <UpdateAnnouncement />
      <UpdateDialog />
    </Guard>
  );
}
