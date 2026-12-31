# Plan: desktop layout and motion parity

Date: 2026-12-31

## Problem

The native DOM frontend replaced the Rune canvas shell to remove the heavy mobile
runtime. Desktop users now notice two regressions compared with the previous Rune
interface:

1. On wide screens the selected-files card used to be anchored to the right of the
   upload form (240 px wide, 16 px gap, aligned with the form top). The DOM rewrite
   unconditionally renders it below the form.
2. The Rune interface animated screen changes (opacity), the selected-files card
   (12 px horizontal offset + opacity), the error notice (8 px vertical offset +
   opacity), and interactive hover/press states. The DOM stylesheet only kept a few
   hover transitions, so route changes, panels, notices, menus and dialogs now snap
   into place.

The design language already requires this motion: hover and colour changes around
150 ms, press scale 0.985 around 120-160 ms, and screen/notice transitions with
opacity or offset in the 120-180 ms range (`DESIGN.md`).

## Options

### A. Restore the side panel with absolute positioning

- Pros: smallest markup change; visually matches the anchored Rune panel.
- Cons: aligning the panel top with the form requires either duplicating the
  heading/status offsets in CSS or adding fragile positioning hacks; it can overlap
  the heading/status card on narrow desktop widths.

### B. Two-column upload layout that overflows the content column (chosen)

- Pros: the form and panel are real flex siblings, so the panel top aligns with the
  form top at every height and status state. The form keeps its 560 px content
  column and the 240 px card extends to the right exactly as before. On screens up
  to 1020 px the same markup stacks vertically, so mobile and narrow desktop keep
  their current order and geometry. No duplicate DOM.
- Cons: the right panel intentionally overflows the centered `content-inner`
  column on wide screens; the geometry must be covered by E2E assertions at both
  wide and narrow widths.

### C. Separate desktop and mobile render trees

- Pros: each layout can be tuned independently.
- Cons: duplicates the upload form and file panel markup and doubles the
  maintenance and test surface for a purely visual difference.

### D. Motion with the View Transitions API

- Pros: browser-native cross-fade snapshots.
- Cons: support differs across mobile browsers, snapshots can interfere with
  focus/typing and fixed overlays, and it does not reproduce the keyed panel and
  notice offsets.

### E. Keyed CSS enter animations driven by render state (chosen)

- Pros: deterministic, small, and works on every supported browser without new
  dependencies. Comparing a screen/files/notice key with the previously rendered
  key reproduces the Rune keyed transitions: navigation fades the new screen,
  changes to the selected-files panel slide it in, a new error notice rises, and
  menus/dialog animate only when newly opened. Unrelated re-renders (typing in a
  password) do not replay animations. `prefers-reduced-motion` already zeroes
  transitions and animations.
- Cons: the keys and flags must stay in sync with state changes; tests need to
  assert both animation presence and the absence of replay on unrelated renders.

### F. Persistent DOM with keyed patching

- Pros: animations could be driven by browser transitions alone.
- Cons: replaces the proven full-render approach with a virtual DOM diff, a much
  larger refactor and regression risk unrelated to the reported regression.

## Decision

Choose **B + E**. They restore the exact old placement and motion with a small,
localized change to the existing DOM renderer, preserve mobile behavior, and keep
the tests focused on user-visible geometry and motion.

## Scope

- `frontend/web/ui.js`: wrap the upload form and selected-files card in an upload
  layout; compute keyed motion flags for screen, files panel, error notice, TTL
  menu, language menu and delete dialog; pass flags into rendered classes.
- `frontend/web/app.css`: restore the wide-screen two-column upload layout for
  viewports above 1020 px, stack it below, add keyed enter animations, and restore
  hover/press transitions for controls from the design language.
- Tests: extend `tests/e2e/browser.test.js` with desktop side-panel geometry,
  narrow stacking, route/panel/notice/dialog/menu animations, no-replay checks and
  reduced-motion checks.
- Documentation: record the desktop selected-files placement in `DESIGN.md` and add
  a scenario entry.

## Test-first sequence

1. Add E2E assertions for the wide-screen side panel, <=1020 px stacking, keyed
   screen/panel/notice/menu/dialog animations, no replay on typing and reduced
   motion. Run them against the current build and record the expected red result.
2. Implement the upload layout, motion flags and CSS.
3. Run `make check`, `make build`, and `npm run test:e2e` until green.
4. Independent review, merge to `main`, deploy, and verify production geometry and
   animation classes on the built release.

## Validation criteria

- At 1440 px the selected-files card is 240 px wide, starts 16 px right of the
  upload form and shares the form's top edge; at 1020 px and below it stacks below
  the form without horizontal overflow.
- Screen changes fade in, changed selected-files cards slide/fade in, new error
  notices rise, and newly opened TTL/language menus and the delete dialog animate.
- Typing or other unrelated renders do not replay those enter animations.
- `prefers-reduced-motion: reduce` leaves zero animation/transition duration.
- `make check`, `make build`, and `npm run test:e2e` pass; existing flows and
  accessibility remain unchanged.
