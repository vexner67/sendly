# Specification: full desktop visual and interaction parity

Date: 2026-12-31

Reference: Rune implementation at commit `2637aad`
(`frontend/src/app.rs`, `ui.rs`, `theme.rs`) and its motion/focus primitives.

## Shell and layout

- Desktop shell (`window.innerWidth > 960`):
  - the page remains centered in a 1728px frame;
  - the sidebar is full viewport height and stays fixed at the top while the
    document scrolls (`position: sticky; top: 0; height: 100vh`);
  - content column keeps max 560px, padding 81/20/64, stack gap 20px;
  - the selected-files card keeps the previously specified 240px right panel
    above 1020px and stacks below at 1020px and below.
- Mobile shell stays the native DOM compact layout with its 56px topbar and
  16px content gutter; shared token and focus corrections do not change its
  geometry or add canvas/GPU requirements.
- On wide desktop (`window.innerWidth > 1020`) the selected-files panel is only
  mounted while the upload form is not busy, matching `upload_drop_enabled` in
  the Rune view; at 1020px and below the stacked panel stays visible while
  uploading. Resizing across the 1020px boundary re-renders the panel state.
- Language trigger is fixed at right 24px, bottom 20px; language list is fixed
  at right 24px, bottom 54px (trigger bottom + 28px height + 6px gap), width
  160px.
- Card spacing:
  - form cards (`ui::form` equivalent: upload, receive link/code) use 20px
    gap between the gap-16 form body and the action button;
  - plain cards (file unlock/legacy, deleted, not-found, share, selected files,
    ready files) use 12px gap;
  - legacy/e2ee metadata summary uses 4px gap;
  - upload over-long password error is placed after the expiry/password row in
    the 16px-gap form body;
  - required-password bubble is absolutely positioned 8px above the password
    input, horizontally centered on it, and does not shift layout.

## Tokens and states

- Light menu shadow: `0 0 0 0.5px #0000001f, 0 4px 8px -1px #00000014,
  0 8px 16px 0 #0000000a`; dark menu shadow unchanged.
- Share command icon colour: `muted` in light mode, `#8f8f8f` in dark mode.
- Inactive navigation index colour is `faint` (`#747474` light, `#848484`
  dark; Rune used `#888888`/`#6a6a6a`, but visible DOM text must meet the
  project's 4.5:1 contrast gate, so the faint hierarchy is kept while the
  values are adjusted to 4.5:1+); inactive label is `muted`; active/hover index
  and label are `ink`.
- Disabled controls keep their normal colours (no opacity dimming) and show
  the default cursor.
- TTL expiry options keep a single highlight: pointer movement updates
  `ttl_highlight` and moves the `.highlighted` class without re-rendering or
  replaying the open fade, and keyboard navigation continues from that option.
- Hover/press surfaces:
  - neutral buttons: hover `surface_hover`, press `surface_pressed`, border
    hover `border_strong`;
  - primary: hover `primary_hover`, press `primary_pressed`;
  - danger: hover and press `danger_surface`, border hover `danger_border`;
  - picker: base `surface`, hover `surface_hover`, press `surface_pressed`,
    drag-over `surface_hover`/accent dashed border;
  - selected-file remove button: hover `surface` (not `surface_hover`), press
    `surface_pressed`;
  - share command: hover `surface_hover`, press scale 0.985, icon hover `ink`;
  - TTL/language option hover and TTL highlight: `field_hover`;
  - language trigger and GitHub link have no hover background; language
    trigger text transitions to `ink` on hover; GitHub link keeps Rune's
    transparent state;
  - press scale 0.985 and 120ms down / 160ms release transform timing apply to
    buttons, picker, share command, nav items, language trigger and password
    toggle.
- Colour/background hover transitions use 150ms ease.

## Focus rings

- Keyboard-only outer rings (2px width, 2px offset, accent unless noted):
  buttons, navigation, GitHub link, menu toggle, language trigger, combobox;
  the share command uses `ink` as its ring colour.
- Text inputs: no browser outline; inset 1px ring in `input_focus` (light
  accent, dark `#6b8fff`) with the field shadow, always for pointer and
  keyboard focus. Invalid inputs keep the 1px `danger_border` and focus ring in
  `danger`; invalid hover does not change the field background.
- Password toggle and error-notice close button: 2px accent ring with 1px
  offset.
- Disabled controls are not focusable.

## Motion

- Screen change, selected-files panel and error notice keep the keyed offsets
  and opacity from the earlier parity fix (12px horizontal panel, 8px vertical
  notice, 180ms).
- Menus (TTL/language) and the delete overlay use the Rune default opacity
  fade only (180ms); the delete dialog itself has no separate scale/transform.
- Required-password bubble, configuration error/retry insertion, inline
  validation errors, upload status boxes and file-route status boxes (legacy
  ready, ready downloads and error phase cancellation) fade in with opacity
  when newly shown and do not replay on unrelated renders or status text
  updates.
- Exiting transient UI fades out over 120ms through an inert,
  `aria-hidden` `#sendly-exit-layer` sibling outside `[data-sendly-ui]`, so
  state updates, focus and queries stay immediate while the previous visual
  fades: screen (`opacity`), TTL/language menus, delete overlay, required
  bubble and status boxes (`opacity`), error notice (`opacity` + 8px downward
  offset), inline validation errors, configuration error/retry controls and
  the selected-files panel (`opacity` + 12px right offset). Ghosts are skipped
  under reduced motion and removed after `animationend` (250ms fallback); all
  `data-*`, role/label/id attributes are stripped, form values cleared, and the
  layer is `inert` and `aria-hidden` outside `[data-sendly-ui]` with shared
  base reset rules.
- Initial page load does not run an enter animation.
- `prefers-reduced-motion: reduce` sets all animation and transition durations
  to zero.

## Verification

- E2E browser tests assert:
  - desktop sidebar sticky/full-height on scroll; language trigger/menu
    coordinates; card gap values and metadata gap; required-bubble position and
    no layout shift;
  - computed colours for nav states, button/picker/share/file-row hover and
    press states, disabled opacity/cursor, input/combobox/toggle focus styles;
  - keyframes for screen/panel/notice/menu/dialog/required/status fades and
    off/offset values, no replay on unrelated renders, reduced-motion zeroes
    durations.
- `make check`, `make build`, `npm run test:e2e` pass.
- Production verification checks computed styles/geometry on the deployed
  release.
