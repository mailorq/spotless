// SPDX-License-Identifier: GPL-3.0-or-later
import { useCallback } from "react";
import { create } from "zustand";
import { catalogs, type Locale, type MessageKey, type PluralMessages } from "./messages";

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

/** `values` fill the placeholders other than `{count}`. */
export function translatePlural(locale: Locale, key: keyof PluralMessages, count: number, values?: Values): string {
  const forms = catalogs[locale].plurals[key];
  const category = new Intl.PluralRules(locale).select(count);
  return format(forms[category] ?? forms.other, { ...values, count: formatNumber(locale, count) });
}

interface LocaleStore {
  locale: Locale;
}

export const useLocaleStore = create<LocaleStore>(() => ({ locale: "en" }));

export function useT() {
  const locale = useLocaleStore((store) => store.locale);
  const t = useCallback((key: MessageKey, values?: Values) => translate(locale, key, values), [locale]);
  const tn = useCallback(
    (key: keyof PluralMessages, count: number, values?: Values) => translatePlural(locale, key, count, values),
    [locale],
  );
  const num = useCallback((value: number) => formatNumber(locale, value), [locale]);
  return { t, tn, num, locale };
}
