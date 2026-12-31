# Plan: full desktop visual and interaction parity with the Rune UI

Date: 2026-12-31

## Problem

The user reported that after the native DOM rewrite the desktop stopped matching
the previous interface: highlights, focus rings, animations, layout and other
details all changed. The rewrite was motivated by mobile startup and rendering
performance, but its presentation layer also replaced desktop behavior. The
requirement is to restore all desktop behavior that existed before the rewrite
while keeping the lightweight native DOM implementation for mobile.

The previous Rune sources are the reference:
`frontend/src/app.rs`, `ui.rs`, `theme.rs` at commit `2637aad`, with the Rune
motion and focus primitives from the pinned Rune revision.

## Audit of differences

The partial fix already restored the desktop selected-files side panel and
keyed screen/panel/notice enter motion. The remaining differences found by
comparing the current DOM app with the Rune reference are:

1. Desktop shell: the sidebar is not fixed to the viewport while long content
   scrolls; it should remain full-height like the Rune desktop root.
2. Explicit states and tokens:
   - language trigger/menu sit at right 20/bottom 18 and right 20/bottom 52
     instead of right 24/bottom 20 and right 24/bottom 54;
   - inactive navigation index uses `muted` instead of `faint`;
   - menu shadows use the wrong light-mode spread;
   - share command icon uses `muted` in dark mode instead of `#8f8f8f`;
   - disabled controls are dimmed to 0.55 and show `not-allowed`, while Rune
     controls keep their appearance and default cursor;
   - danger button active fill is wrong;
   - picker hover/press fills and remove-file hover fill differ;
   - GitHub link has a hover fill that Rune did not have;
   - several controls lost press scale 0.985 (navigation, language trigger,
     password visibility toggle) or the 0.12/0.16s press timing;
   - invalid text inputs dim/hover differently and show the browser outline;
3. Focus rings:
   - text inputs must use an inset 1px ring (accent normally, danger when
     invalid) with no browser outline; invalid inputs keep a danger border;
   - the expiry combobox uses an outer 2px accent ring, not an inset ring;
   - password toggle and error-notice close rings use a 1px offset.
4. Layout and spacing:
   - file unlock, legacy, deleted and not-found cards use form gap 20 instead
     of card gap 12; legacy metadata spacing is 16 instead of 4;
   - upload over-long password error sits inside the password field instead of
     below the expiry/password row in the form body;
   - the required-password bubble participates in layout below the input
     instead of floating 8px above the input (no layout shift).
5. Motion:
   - Rune's default enter transition for menus, dialogs, alerts and other new
     children is an opacity fade; the current DOM adds vertical movement to menus
     and scale to the delete dialog;
   - the dialog overlay fades as a unit, not the dialog separately;
   - required-password bubbles and upload status boxes also fade in;
   - error notice/panel/screen offsets remain as explicitly defined in Rune
     (8px vertical, 12px horizontal, opacity).
6. Language and dialog details:
   - delete-dialog body copy is muted;
   - menu options and other interactions keep the 150ms color/fill motion.

## Options

### A. Restore the Rune runtime for desktop and keep DOM only for mobile

- Pros: literal desktop parity.
- Cons: reintroduces the 22.6 MB Wasm runtime and WebGPU/WebGL dependency for
  desktop, duplicates the complete state machine and crypto integration in two
  frontends, doubles the test matrix, and contradicts the portable core. It also
  risks breaking the full existing browser suite and violates the minimal
  complexity rule.

### B. Port the Rune theme, layout and motion rules into the DOM presentation

- Pros: keeps one state machine and the small Rust/Wasm core; desktop receives
  the exact Rune tokens, geometry, focus rings, hover/press states, card spacing
  and keyed motion, while mobile stays on the lightweight DOM shell and its
  compact layout. No extra runtime or network cost.
- Cons: requires a careful component-by-component audit and browser assertions
  for computed styles; browser-native DOM rendering can differ slightly in
  antialiasing from Rune canvas.

### C. Keep current DOM styles and only document differences

- Pros: no work.
- Cons: does not satisfy the user's explicit requirement to restore desktop
  behavior.

## Decision

Choose **B**. The DOM presentation is split explicitly into the desktop shell
(wide layout, fixed sidebar, side files panel, desktop focus/motion parity) and
the mobile shell (compact layout and lightweight rendering preserved). Shared
component states follow the Rune reference on both shells where they do not
affect mobile performance. Browser tests assert computed colors, geometry,
outline/box-shadow focus styles, press transforms, keyframes and reduced-motion
behavior before implementation.

## Test-first sequence

1. Extend `tests/e2e/browser.test.js` with desktop shell/geometry assertions,
   hover/press/focus computed-style assertions, card spacing, invalid/disabled
   states, keyed fade keyframes for menus/dialog/required bubble and reduced
   motion. Run them against the current branch tip and record the expected red
   result.
2. Implement the DOM/CSS parity changes listed above.
3. Run `make check`, `make build`, and `npm run test:e2e` until green.
4. Independent review, merge into `main`, deploy, verify production desktop
   computed styles/geometry, and update validation records.

## Validation criteria

- Desktop sidebar stays full-height/fixed while content scrolls; language
  trigger and menu use the Rune coordinates.
- All Rune tokens, shadows, hover fills, press scales/timings, disabled states
  and focus rings match the reference values on desktop.
- Cards use Rune spacing; upload password errors and required bubbles match the
  Rune placement and do not shift layout.
- Menus and the delete overlay fade in with opacity only; notice and panel keep
  their Rune offsets; unrelated renders do not replay; reduced motion zeroes
  all durations.
- Mobile keeps the native DOM shell and compact layout; existing mobile flows
  and performance remain intact.
- `make check`, `make build`, and `npm run test:e2e` pass; independent review
  approves.
