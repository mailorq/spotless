# 0015 List virtualization

Date verified: 2026-11-02 (npm registry through `npm view <name> time license dependencies peerDependencies dist`, package sources in `node_modules`)

## Finding

- Candidates, all MIT: `@tanstack/react-virtual` (latest 3.14.25), `react-window` (latest 2.5.3), `react-virtuoso` (latest 4.18.20). Releases at least 7 days old on 2026-11-02: `@tanstack/react-virtual` 3.14.22 (2026-10-22), `react-window` 2.5.0 (2026-10-22), `react-virtuoso` 4.18.19 (2026-10-13).
- `@tanstack/react-virtual` 3.14.22 depends only on `@tanstack/virtual-core` 3.19.7 (MIT, same repository) and takes React 16.8 to 19 as peers. It renders no markup of its own: the list keeps its roles (`grid`, `listbox`) and attributes. Its `rangeExtractor` option decides which rows are rendered, so the row that holds the keyboard focus can stay mounted while it is scrolled out of view.
- `react-window` 2.5.0 has no dependencies and renders the list element and the rows itself; the rendered range has no hook for an extra row, so a focused row is unmounted when it scrolls away and the focus falls back to the page.
- `react-virtuoso` 4.18.19 has no dependencies, measures every row and brings its own scroller, header and footer components; the list here has rows of known height and does not need the measurement.
- Rows are positioned with `transform` set through the style property of the element, which the content security policy (`style-src 'self'`) allows; no style attribute or style element is written.
- `eslint-plugin-react-hooks` 7.1.1 warns (`react-hooks/incompatible-library`) wherever `useVirtualizer` is called, because React Compiler cannot memoize the functions it returns. The project is not built with React Compiler.

## Decision

- `@tanstack/react-virtual` 3.14.22, pinned exactly in `package.json` and the lockfile.
- `useVirtualizer` has two callers: `src/ui/useVirtualRows.ts` for lists and `src/features/library/useWall.ts` for the rows of the wall of covers. The first gives a list a single tab stop, moves the focus with the arrow, page, Home and End keys, and keeps the focused row rendered. Short lists that render all their entries, the queue and the cards of the search results, keep their single tab stop with `src/ui/useTabStop.ts`. When the entry that has the focus is removed, disabled or hidden, `src/app/keptFocus.ts` gives the focus to the tab stop of the same list, else to the closest element around it that can have the focus, else to the open view. Both callers carry the `"use no memo"` directive, and the lint rule above is turned off for these two files.
- Row heights are fixed per row kind and set in rem; the hook converts them with the root font size, so rows follow the text size.
- Lists load pages of at most 500 entries (the backend limit) as the rendered range comes near the loaded end: within 60 rows for track lists, within 4 rows for the album and artist cards of the library panel, within 6 rows for the wall. A page that repeats an entry already shown is merged by id. After an import a list loads again as many entries as it shows, at least one page, and replaces them at once, so counts that changed are updated and the rows on screen, with the keyboard focus, stay until the new ones arrive.

## Sources

- https://registry.npmjs.org/@tanstack/react-virtual, https://registry.npmjs.org/@tanstack/virtual-core
- https://registry.npmjs.org/react-window, https://registry.npmjs.org/react-virtuoso
- `@tanstack/virtual-core` 3.19.7 sources: `dist/esm/index.js` (`defaultRangeExtractor`, `observeElementRect`); `@tanstack/react-virtual` 3.14.22 sources: `dist/esm/index.js`
- `eslint-plugin-react-hooks` 7.1.1 sources: the known incompatible library list in `cjs/eslint-plugin-react-hooks.development.js`
