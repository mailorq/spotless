// SPDX-License-Identifier: GPL-3.0-or-later
import { useT } from "../i18n";
import type { MessageKey } from "../i18n/messages";
import { THEMES, type Theme, useThemeStore } from "./theme";

const THEME_LABEL: Record<Theme, MessageKey> = {
  system: "settings.theme.system",
  light: "settings.theme.light",
  dark: "settings.theme.dark",
};

export function Preferences() {
  const { t } = useT();
  const theme = useThemeStore((store) => store.theme);
  const setTheme = useThemeStore((store) => store.setTheme);

  return (
    <div className="preferences">
      <label>
        {t("settings.theme")}
        <select value={theme} onChange={(event) => setTheme(event.currentTarget.value as Theme)}>
          {THEMES.map((option) => (
            <option key={option} value={option}>
              {t(THEME_LABEL[option])}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
