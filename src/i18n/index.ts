// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback } from "react";
import { create } from "zustand";
import { catalogs, LOCALES, type Locale, type MessageKey, type PluralMessages } from "./messages";

const STORAGE_KEY = "spotless.locale";

export type Values = Record<string, string | number>;

/** Replaces `{name}` placeholders. The result is rendered as text, never as markup. */
export function format(template: string, values: Values = {}): string {
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    Object.hasOwn(values, name) ? String(values[name]) : match,
  );
}

export function translate(locale: Locale, key: MessageKey, values?: Values): string {
  return format(catalogs[locale].messages[key], values);
}

const numberFormats = new Map<Locale, Intl.NumberFormat>();

/** Digits grouped the way the locale writes them, such as 12,500 or 12 500. */
export function formatNumber(locale: Locale, value: number): string {
  let formatter = numberFormats.get(locale);
  if (!formatter) {
    formatter = new Intl.NumberFormat(locale);
    numberFormats.set(locale, formatter);
  }
  return formatter.format(value);
}

export function translatePlural(locale: Locale, key: keyof PluralMessages, count: number): string {
  const forms = catalogs[locale].plurals[key];
  const category = new Intl.PluralRules(locale).select(count);
  return format(forms[category] ?? forms.other, { count: formatNumber(locale, count) });
}

function isLocale(value: unknown): value is Locale {
  return LOCALES.some((locale) => locale === value);
}

function storedLocale(): Locale | null {
  try {
    const value = localStorage.getItem(STORAGE_KEY);
    return isLocale(value) ? value : null;
  } catch {
    return null;
  }
}

/** The saved choice, otherwise Russian for Russian systems and English for everything else. */
export function initialLocale(): Locale {
  return storedLocale() ?? (navigator.language.toLowerCase().startsWith("ru") ? "ru" : "en");
}

interface LocaleStore {
  locale: Locale;
  setLocale: (locale: Locale) => void;
}

export const useLocaleStore = create<LocaleStore>((set) => ({
  locale: initialLocale(),
  setLocale: (locale) => {
    try {
      localStorage.setItem(STORAGE_KEY, locale);
    } catch {
      // The choice still applies for this session.
    }
    document.documentElement.lang = locale;
    set({ locale });
  },
}));

export function useT() {
  const locale = useLocaleStore((store) => store.locale);
  const t = useCallback((key: MessageKey, values?: Values) => translate(locale, key, values), [locale]);
  const tn = useCallback((key: keyof PluralMessages, count: number) => translatePlural(locale, key, count), [locale]);
  const num = useCallback((value: number) => formatNumber(locale, value), [locale]);
  return { t, tn, num, locale };
}
