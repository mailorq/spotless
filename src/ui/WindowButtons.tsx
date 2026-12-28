// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../i18n";
import { appWindow, windowFrame } from "../ipc/window";
import { useWindowStore } from "../state/window";
import { Icon } from "./Icon";

/** Minimize, maximize and close at the right end of the top edge, where the page draws it. */
export function WindowButtons() {
  const { t } = useT();
  const maximized = useWindowStore((store) => store.maximized);
  if (windowFrame() !== "none") return null;
  const size = maximized ? t("window.restore") : t("window.maximize");
  return (
    <div className="window-buttons" role="group" aria-label={t("window.buttons")}>
      <button
        type="button"
        className="window-button"
        aria-label={t("window.minimize")}
        title={t("window.minimize")}
        onClick={() => void appWindow.minimize()}
      >
        <Icon name="minimize" />
      </button>
      <button
        type="button"
        className="window-button"
        aria-label={size}
        title={size}
        onClick={() => void appWindow.toggleMaximize()}
      >
        <Icon name={maximized ? "restore" : "maximize"} />
      </button>
      <button
        type="button"
        className="window-button window-button--close"
        aria-label={t("window.close")}
        title={t("window.close")}
        onClick={() => void appWindow.close()}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
