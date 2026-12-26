// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../i18n";
import { dragRegion, windowFrame } from "../ipc/window";
import { WindowButtons } from "../ui/WindowButtons";

/** The top edge of a screen without the header: such a window could not be moved or closed. */
export function TitleBar() {
  const { t } = useT();
  if (windowFrame() === "system") return null;
  return (
    <div className="title-bar" {...dragRegion()}>
      <span className="title-bar__name">{t("app.title")}</span>
      <WindowButtons />
    </div>
  );
}
