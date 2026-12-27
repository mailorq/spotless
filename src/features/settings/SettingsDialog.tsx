// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";
import { useT } from "../../i18n";
import { updatesSupported } from "../../ipc/platform";
import { useLocationStore } from "../../state/location";
import { useUpdateStore } from "../../state/updates";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { AppearanceSection, ImportSection, LibrarySection, LogSection, UpdatesSection } from "./SettingsSections";

/** Theme, the folder of the library, how imports keep the audio, updates and the log. */
export function SettingsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useT();

  // Every opening shows the free space as it is now and no folder from an earlier visit, except a
  // switch that was left running and what it answered.
  useEffect(() => {
    if (!open) return;
    const { busy, error, reset, load } = useLocationStore.getState();
    if (busy !== "using" && error === null) reset();
    void load();
    useUpdateStore.getState().forget();
  }, [open]);

  // The browser closes the dialog on a repeated Escape whatever the page says, so closing always
  // succeeds; a switch that runs keeps going and its answer waits for the next opening.
  const close = () => {
    const { busy, reset } = useLocationStore.getState();
    if (busy !== "using") reset();
    onClose();
  };

  return (
    <Dialog open={open} onClose={close} labelledBy="settings-title" className="settings">
      <div className="dialog__head">
        <h2 id="settings-title" className="dialog__title">
          {t("settings.title")}
        </h2>
        <button
          type="button"
          className="icon-button"
          aria-label={t("common.close")}
          title={t("common.close")}
          data-autofocus
          onClick={close}
        >
          <Icon name="close" />
        </button>
      </div>
      <AppearanceSection />
      <LibrarySection />
      <ImportSection />
      {updatesSupported() && <UpdatesSection />}
      <LogSection />
    </Dialog>
  );
}
