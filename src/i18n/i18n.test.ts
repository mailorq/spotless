// SPDX-License-Identifier: GPL-3.0-or-later
import { CONTAINERS, FAILURE_CODES, REFUSAL_CODES } from "../ipc/import";
import { COMMAND_ERRORS } from "../ipc/invoke";
import { ERROR_MESSAGE } from "./errors";
import { format, formatNumber, translate, translatePlural } from "./index";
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

  it("group the digits of counts and choose plural forms", () => {
    expect(formatNumber("en", 12_500)).toBe("12,500");
    expect(translatePlural("en", "tracks.count", 50_000)).toBe("50,000 tracks");
    expect(translatePlural("en", "queue.more", 1)).toBe("and 1 more track");
    expect(translatePlural("en", "queue.more", 2)).toBe("and 2 more tracks");
  });

  it("fill placeholders and leave unknown ones visible", () => {
    expect(format("{a} and {b}", { a: 1 })).toBe("1 and {b}");
    expect(translate("en", "library.play", { title: "<b>x</b>" })).toBe("Play <b>x</b>");
  });
});
