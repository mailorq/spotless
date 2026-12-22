// SPDX-License-Identifier: GPL-3.0-or-later
import type { KeyboardEvent } from "react";
import { useT } from "../../i18n";
import { clearSearch, showResults, typeQuery, useSearchStore } from "../../state/search";
import { Icon } from "../../ui/Icon";

const FIELD_ID = "search-field";

export function focusSearchField({ select = false } = {}) {
  const field = document.getElementById(FIELD_ID);
  field?.focus();
  if (select && field instanceof HTMLInputElement) field.select();
}

interface SearchFieldProps {
  /** Called when the field leads to the results, so that what covers them can give way. */
  onSearch?: () => void;
}

export function SearchField({ onSearch }: SearchFieldProps) {
  const { t } = useT();
  const text = useSearchStore((store) => store.text);

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    // While a character is being composed, the keys belong to the input method.
    if (event.nativeEvent.isComposing || text === "") return;
    if (event.key === "Escape") {
      event.preventDefault();
      clearSearch();
    } else if (event.key === "ArrowDown" && !event.altKey) {
      event.preventDefault();
      onSearch?.();
      showResults("first");
    }
  };

  return (
    <form
      role="search"
      className="search"
      onSubmit={(event) => {
        event.preventDefault();
        onSearch?.();
        showResults(null);
      }}
    >
      <Icon name="search" />
      <input
        id={FIELD_ID}
        className="search__input"
        type="search"
        value={text}
        placeholder={t("search.label")}
        aria-label={t("search.label")}
        aria-keyshortcuts="Control+F Meta+F"
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        enterKeyHint="search"
        onChange={(event) => {
          onSearch?.();
          typeQuery(event.target.value);
        }}
        onKeyDown={onKeyDown}
      />
      {text !== "" && (
        <button
          type="button"
          className="icon-button search__clear"
          aria-label={t("search.clear")}
          title={t("search.clear")}
          onClick={() => {
            clearSearch();
            focusSearchField();
          }}
        >
          <Icon name="close" />
        </button>
      )}
    </form>
  );
}
