# Specification: desktop layout and motion parity

Date: 2026-12-31

## Layout contract

- The upload route keeps its existing heading, status/config messages and form
  card inside a `.stack`.
- The form card and selected-files card are placed in `.upload-layout`:
  - `.upload-main` holds the form card;
  - `.selected-files-panel` holds the selected-files card and renders only when
    files are selected on an upload route.
- At viewport widths above 1020 px the layout is a non-wrapping row:
  - the form keeps the 100% width of the content column;
  - the selected-files panel is 240 px wide, does not shrink, has a 16 px gap from
    the form and is aligned to the form's top edge;
  - the panel extends to the right of the centered content column, matching the
    previous anchored Rune panel.
- At viewport widths of 1020 px and below the layout is a column with a 16 px gap;
  the panel is full width below the form, matching the previous behavior.
- Share, receive, file, deleted and not-found routes are unchanged.

## Motion contract

- Motion is enabled with keyed CSS classes computed during `render()`:
  - screen: `.screen-enter` on the `.screen` wrapper when the route/share/deleted
    screen key changes after the first render; animation is opacity 0→1 over
    180 ms;
  - selected files: `.motion-panel-enter` on the selected-files card when its
    visible files key (names and sizes) changes; animation is opacity 0→1 with a
    12 px horizontal offset over 180 ms;
  - error notice: `.motion-notice-enter` when the visible error text changes from
    absent/other; animation is opacity 0→1 with an 8 px vertical offset over
    180 ms;
  - TTL menu, language menu and delete dialog animate only on their closed→open
    transition: menus use a short opacity/offset enter, the dialog uses an
    overlay fade and a subtle scale/opacity enter.
- The first render after page load does not replay the screen enter animation;
  initial content is immediately visible.
- Re-renders caused by typing, focus changes, copy feedback or other state updates
  that keep the same keys must not carry enter-animation classes.
- Interactive controls keep hover transitions around 150 ms and press scale 0.985
  around 120-160 ms for buttons, the file picker and the copy command, plus hover
  colour/background transitions for inputs, combobox, password toggle, menu
  options, GitHub link, language trigger and error notice close button.
- `prefers-reduced-motion: reduce` disables animation and transition durations.

## Accessibility and performance

- Enter animations use only `opacity` and `transform`, never layout properties, so
  they do not delay input or shift focus targets.
- Existing focus preservation, modal focus trap, ARIA roles, keyboard handling and
  geometry contracts remain unchanged.
- No new dependencies, assets or Wasm size changes are introduced.

## Verification

- Browser E2E in `tests/e2e/browser.test.js` covers:
  - 1440 px side panel geometry (x, y, width, gap) and form geometry;
  - 1020 px and narrow mobile stacking without overflow;
  - screen, selected-files, error notice, menu and dialog animation classes and
    computed animation names;
  - no replay when typing into the password field after a screen or panel change;
  - reduced-motion mode reports zero animation and transition durations.
- `make check`, `make build`, `npm run test:e2e` pass locally.
- Production deployment verifies the same geometry and animation classes on
  `https://sendly.vexner.tech`.
