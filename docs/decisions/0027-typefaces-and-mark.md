# 0027 Typefaces and the mark

Date verified: 2026-12-26 (npm registry, package contents of the versions below, gnu.org, spdx.org; WebView2 runtime 159 on Windows 11)

## Finding

- The system fonts differ from one platform to the next, and Segoe UI Variable is only on Windows 11.
- Montserrat, Manrope, Plus Jakarta Sans and Outfit are under OFL-1.1. The licence allows a font to be bundled with any software if its copyright notice and the licence go with it. GNU lists it as a free licence for fonts.
- `@fontsource-variable/montserrat` 6.0.0 and `@fontsource-variable/manrope` 6.0.0 hold one variable file per script, with the ranges of characters in `wght.css`, and the licence text in `LICENSE`. The upright files of both are 264 KB. A web view loads a file only when a character of its range is shown.
- Letters by family: Montserrat has Latin, Cyrillic and Vietnamese, Manrope the same and Greek. Plus Jakarta Sans has only a few extended Cyrillic letters and Outfit none, so a Russian title would be set in another font than the ones around it.
- Vite turns assets below 4 KB into data URLs. `manrope-cyrillic-ext` is 2 KB, and `default-src 'self'` takes no font from a data URL.
- `tauri icon` 2.12.3 takes an SVG file as its source.

## Decision

- Montserrat for what names things: the name of the application, titles, headings, names on tiles, the track that plays, and buttons. Manrope for everything that is read: rows, captions, times, hints. The tokens are `--font-display` and `--font-text`; the system fonts follow in both for the scripts the two do not have.
- The fonts are part of the application and are never loaded from the network. `assetsInlineLimit` is 0, so every asset stays a file.
- OFL-1.1 is on the list of allowed licences, and the notice of third-party software takes the texts from the packages.
- The mark is `assets/app-icon.svg`: four bars of a level meter, moved against each other, in one yellow on black. The icons in `src-tauri/icons` are made from it with `npx tauri icon assets/app-icon.svg`; the folders for Android and iOS are not kept.
- The header and the bar of the first start show the mark beside the name. Over a column of covers only the mark is seen, and the name stays the heading for assistive technology. The mark is the only thing in the window with a colour of its own.

## Sources

- https://registry.npmjs.org/@fontsource-variable/montserrat, https://registry.npmjs.org/@fontsource-variable/manrope, https://registry.npmjs.org/@fontsource-variable/plus-jakarta-sans, https://registry.npmjs.org/@fontsource-variable/outfit
- https://spdx.org/licenses/OFL-1.1.html, https://www.gnu.org/licenses/license-list.html#SILOFL
- https://vite.dev/config/build-options.html#build-assetsinlinelimit
- `npx tauri icon --help` of 2.12.3
