// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect } from "react";
import { useT } from "../../i18n";
import { useLocationStore } from "../../state/location";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { AppearanceSection, ImportSection, LibrarySection } from "./SettingsSections";

/** Theme, the folder of the library and how imports keep the audio. */
export function SettingsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useT();

  // Every opening shows the free space as it is now and no folder from an earlier visit.
  useEffect(() => {
    if (!open) return;
    const { reset, load } = useLocationStore.getState();
    reset();
    void load();
  }, [open]);

  // A switch that runs is seen through, so that its failure is shown.
  const close = () => {
    const { busy, reset } = useLocationStore.getState();
    if (busy === "using") return;
    reset();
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
    </Dialog>
  );
}
