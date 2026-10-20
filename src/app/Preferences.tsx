// SPDX-License-Identifier: GPL-3.0-or-later
import { useLocaleStore, useT } from "../i18n";
import { catalogs, LOCALES, type Locale, type MessageKey } from "../i18n/messages";
import { THEMES, type Theme, useThemeStore } from "./theme";

const THEME_LABEL: Record<Theme, MessageKey> = {
  system: "settings.theme.system",
  light: "settings.theme.light",
  dark: "settings.theme.dark",
};

export function Preferences() {
  const { t, locale } = useT();
  const setLocale = useLocaleStore((store) => store.setLocale);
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
      <label>
        {t("settings.language")}
        <select value={locale} onChange={(event) => setLocale(event.currentTarget.value as Locale)}>
          {LOCALES.map((option) => (
            <option key={option} value={option} lang={option}>
              {catalogs[option].name}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
