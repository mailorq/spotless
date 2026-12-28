# Look and layout of the interface

Date verified: 2026-12-26 (MDN browser-compat-data, main branch; Microsoft Learn; sources of Tauri 2.12.4, tauri-runtime-wry 2.12.2, wry 0.57.0 and tao 0.37.1; WebView2 runtime 159 on Windows 11)

## Context

Beside its mark ([typefaces and mark](typefaces-and-mark.md)) the application has no colour of its own, and the covers are the only pictures in it. The window is used all day next to other programs, in both themes, and from 800x520 up to a full screen, with the text up to twice as large.

## Finding

Colour and layout:

- Spotify asks for a background taken from the artwork and for covers that are not cropped or covered. Its desktop application has three areas side by side: the library, the open view and what plays.
- Apple asks for controls in one colour where the content is colourful, for no meaning that is told by colour alone, and for the background to reach under the bars.

What the style sheet needs, by the first version that has it:

| Feature | Chromium | Safari | Firefox |
|---|---|---|---|
| `oklch()` | 111 | 15.4 | 113 |
| `color-mix()` | 111 | 16.2 | 113 |
| `@property` | 85 | 16.4 | 128 |
| `@container` and its units | 105 | 16 | 110 |
| `:has()` | 105 | 15.4 | 121 |
| `document.startViewTransition` | 111 | 18 | 144 |
| `animation-timeline` | 115 | 26 | 159 |
| `timeline-scope` | 116 | 26 | 159 |
| `scale` as a property | 104 | 14.1 | 72 |
| `overflow: clip` | 90 | 16 | 81 |
| `overscroll-behavior`, also without anything to scroll | 144 | no | 150 |

Movement of the page:

- WebView2 pulls every scroller and the page past their ends when the wheel events are precise, as those of a touchpad are, on both axes and also when there is nothing to scroll.
- `overscroll-behavior: none` stops that. On an element with `overflow: hidden`, such as a cover or a cut title, it also keeps the wheel from the list around the element.
- A pinch on a touchpad arrives as a wheel event with `ctrlKey` set while no key is held. It enlarges the page like a picture that can then be moved in the window.

The top edge of the window:

- wry switches on the support for `app-region` in WebView2. In the window of Tauri, where WebView2 has a window of its own, a region with `app-region: drag` had no effect: the page got the mouse events and the window did not move (tried on WebView2 159).
- Tauri has a script of its own for `data-tauri-drag-region`. It calls `start_dragging` for a press and `internal_toggle_maximize` for a double click, and leaves out buttons, fields and links inside of the region.
- Windows 11 shows the snap layouts over a maximize button when the window under the pointer answers `WM_NCHITTEST` with `HTMAXBUTTON`. WebView2 reports such a region only to a host that draws it by composition (`ICoreWebView2CompositionController4`), which Tauri does not do.
- tao keeps the frame of an undecorated window, so its shadow, its round corners and its edges for resizing stay. A maximized window has the size of the work area.

## Decision

Colour:

- The window is lit by covers. The open view has the light of its cover (`--view-light`); the ground, the player and the queue have that of the track that plays (`--now-light`). Controls are neutral.
- A cover gives only its hue and the strength of its colour (`src/ui/light.ts`). The theme sets the lightness, so no picture can make a text unreadable. A test goes through all hues: the least contrast is 4.5 for texts and 3 for controls.
- What plays is marked by its colour and by moving bars, and named for screen readers.
- An album without a cover shows a record in one of eight tones, which lights the window too. A grey cover gives grey light.

Layout:

- The library, the view and the queue lie on a common ground with gaps of 8 px between them and no lines. The albums are a wall of covers. The header of a view scrolls away with its rows, and the column heads stay.
- Sizes inside of an area follow its width by container queries. The number column of a list and the columns of the wall are measured, since a table tells a screen reader how many columns it has.
- The player bar has one height in every state.

Motion:

- A cover flies from the wall to the header of its album and back by a view transition; the light changes within 600 ms. What a transition captures takes no clicks until it ends, so only the open view is captured, and the queue and the notices where they lie over it. Both are off with `prefers-reduced-motion`. A web view without view transitions or scroll timelines shows the same screens without them.

A fixed page:

- Only lists move, along their axis and up to their ends. `overscroll-behavior: none` is on the page and on the elements with `overflow: hidden auto`, and on nothing else; a test compares the two sets. The lists inside a dialog are left out, or the wheel over a short one would not reach the dialog, which has it.
- A pinch is stopped. The zoom by the keyboard and by Ctrl with the wheel lays the page out again and stays.

Widths:

- A divider lies in each gap beside the view. The library gets 14 to 26 rem or only its covers, the queue 16 to 30 rem, and the view keeps at least 24 rem.
- The dividers move by the pointer and by the keys, as separators with a value. A double click or Delete restores the width.
- The widths are kept in the storage of the web view, apart from what is shown: a small window narrows the queue and a large one gives the chosen width back, unless the library was given another width in the small one. The queue then stays as wide as it was seen.
- They exist from 68.75 em on, where the three areas lie side by side. Below that the window decides: covers only, or a library that slides in.
- During a drag only the widths in the shell change, once per frame, and they are not inherited. The tiles of the wall take their place and size from properties of the wall, so none of them renders.

The top edge:

- On Windows the main window has no decorations. The header is the top of the window, with the buttons for minimizing, maximizing and closing at its right end. The first start and the failure screens have a bar in its place, and an open dialog has the same edge, since the browser makes the page behind it inert. A screen that fails while it renders gives way to one with this edge and a button that loads the page again.
- `data-tauri-drag-region` moves the window. The commands of the window are granted by name in `src-tauri/capabilities/windows.json` and `macos.json`.
- The snap layouts do not open over the maximize button. Win+Z, Win with the arrow keys and dragging to an edge of the screen do the same. They could be had by a native window over the button, in unsafe code that the workspace forbids.
- A right click on the header does not open the menu of the window; Alt+Space does.
- macOS keeps its buttons over the page (`title_bar_style` Overlay), and Linux keeps the frame of the system. Neither has been tried.

## Limits

- A web view that is older than the versions above lacks single effects, and one without `oklch()` lacks the colours. Safari has no `overscroll-behavior` for a list that has nothing to scroll, so such a list may give way on macOS.
- If the page itself does not load, the window has no buttons on Windows. Alt+F4 and the taskbar close it.

## Sources

- https://developer.spotify.com/documentation/design
- https://newsroom.spotify.com/2023-06-20/spotify-desktop-experience-redesign-your-library-now-playing-views-customize/
- https://developer.apple.com/design/human-interface-guidelines/color
- https://developer.apple.com/design/human-interface-guidelines/layout
- https://github.com/mdn/browser-compat-data (`css`, `api/Document.json`)
- https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2settings9
- https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2compositioncontroller4
- `tauri` 2.12.4, `src/window/scripts/drag.js`; `wry` 0.57.0, `src/webview2/mod.rs`; `tao` 0.37.1 and `tauri-runtime-wry` 2.12.2, `undecorated_resizing.rs`
