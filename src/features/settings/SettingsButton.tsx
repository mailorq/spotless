// SPDX-License-Identifier: GPL-3.0-or-later
import { useEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import { Icon } from "../../ui/Icon";
import { SettingsDialog } from "./SettingsDialog";

/** The gear in the header; the focus comes back to it when the settings close. */
export function SettingsButton() {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(false);

  // Runs after the dialog closed, when the page behind it takes the focus again.
  useEffect(() => {
    if (wasOpen.current && !open) button.current?.focus();
    wasOpen.current = open;
  }, [open]);

  return (
    <>
      <button
        ref={button}
        type="button"
        className="icon-button"
        aria-label={t("settings.open")}
        title={t("settings.open")}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <Icon name="settings" />
      </button>
      <SettingsDialog open={open} onClose={() => setOpen(false)} />
    </>
  );
}
