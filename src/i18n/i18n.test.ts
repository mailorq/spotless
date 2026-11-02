// SPDX-License-Identifier: GPL-3.0-or-later
import { CONTAINERS, FAILURE_CODES, REFUSAL_CODES } from "../ipc/import";
import { COMMAND_ERRORS } from "../ipc/invoke";
import { ERROR_MESSAGE } from "./errors";
import { format, formatNumber, initialLocale, translate, translatePlural, useLocaleStore } from "./index";
import { catalogs, LOCALES } from "./messages";

describe("translations", () => {
  it("define every message and every plural category in each locale", () => {
    const keys = Object.keys(catalogs.en.messages).sort();
    for (const locale of LOCALES) {
      const { messages, plurals } = catalogs[locale];
      expect(Object.keys(messages).sort()).toEqual(keys);
      for (const value of Object.values(messages)) {
        expect(value.trim()).not.toBe("");
      }
      const categories = new Intl.PluralRules(locale).resolvedOptions().pluralCategories;
      for (const forms of Object.values(plurals)) {
        for (const category of categories) {
          expect(forms[category] ?? forms.other).toBeTruthy();
        }
      }
    }
  });

  it("use the same placeholders in every locale", () => {
    const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();
    for (const [key, english] of Object.entries(catalogs.en.messages)) {
      expect(placeholders(catalogs.ru.messages[key as keyof typeof catalogs.ru.messages]), key).toEqual(
        placeholders(english),
      );
    }
  });

  it("name every code the Rust side sends", () => {
    for (const locale of LOCALES) {
      const { messages } = catalogs[locale];
      for (const code of REFUSAL_CODES) expect(messages[`refusal.${code}`], code).toBeTruthy();
      for (const code of FAILURE_CODES) expect(messages[`failure.${code}`], code).toBeTruthy();
      for (const code of CONTAINERS) expect(messages[`container.${code}`], code).toBeTruthy();
      for (const code of COMMAND_ERRORS) expect(messages[ERROR_MESSAGE[code]], code).toBeTruthy();
    }
    expect(new Set(Object.values(ERROR_MESSAGE)).size).toBe(COMMAND_ERRORS.length);
  });

  it("group the digits of counts the way each locale writes them", () => {
    expect(formatNumber("en", 12_500)).toBe("12,500");
    expect(formatNumber("ru", 12_500)).toBe("12 500");
    expect(translatePlural("en", "tracks.count", 50_000)).toBe("50,000 tracks");
    expect(translatePlural("ru", "tracks.count", 50_001)).toBe("50 001 трек");
    expect(translatePlural("ru", "import.audioFiles", 3)).toBe("3 аудиофайла");
    expect(translatePlural("ru", "import.notTried", 5)).toBe("5 файлов не проверялись.");
  });

  it("fill placeholders and leave unknown ones visible", () => {
    expect(format("{a} and {b}", { a: 1 })).toBe("1 and {b}");
    expect(translate("en", "library.play", { title: "<b>x</b>" })).toBe("Play <b>x</b>");
  });

  it("choose Russian plural forms", () => {
    expect(translatePlural("ru", "queue.more", 1)).toBe("и еще 1 трек");
    expect(translatePlural("ru", "queue.more", 3)).toBe("и еще 3 трека");
    expect(translatePlural("ru", "queue.more", 5)).toBe("и еще 5 треков");
    expect(translatePlural("ru", "queue.more", 21)).toBe("и еще 21 трек");
    expect(translatePlural("en", "queue.more", 1)).toBe("and 1 more track");
    expect(translatePlural("en", "queue.more", 2)).toBe("and 2 more tracks");
  });
});

describe("locale choice", () => {
  afterEach(() => {
    localStorage.clear();
    vi.restoreAllMocks();
  });

  it("follows the system language until the user chooses", () => {
    vi.spyOn(navigator, "language", "get").mockReturnValue("ru-RU");
    expect(initialLocale()).toBe("ru");
    vi.spyOn(navigator, "language", "get").mockReturnValue("de-DE");
    expect(initialLocale()).toBe("en");
  });

  it("remembers the chosen locale and ignores invalid stored values", () => {
    useLocaleStore.getState().setLocale("ru");
    expect(document.documentElement.lang).toBe("ru");
    vi.spyOn(navigator, "language", "get").mockReturnValue("en-US");
    expect(initialLocale()).toBe("ru");
    localStorage.setItem("spotless.locale", "xx");
    expect(initialLocale()).toBe("en");
  });
});
