<!--
 Copyright (c) 2026 anatawa12 and other contributors
 SPDX-License-Identifier: MPL-2.0

 This Source Code Form is subject to the terms of the Mozilla Public
 License, v. 2.0. If a copy of the MPL was not distributed with this
 file, You can obtain one at http://mozilla.org.
-->

# Theme tokens ↔ old-UI mapping

The typed token system (`crate::theme`) mirrors the old UI's styling source of
truth so the gpui app renders the same design without a browser:

| Source | Authority for |
| --- | --- |
| `vrc-get-gui/app/globals.css` (`:root`, `.dark`, `.system`) | the semantic color CSS variables and `--radius` |
| Tailwind v4's default scale at a 16px root font size | spacing (`p-4`), sizes (`h-9`), text (`text-sm`), shadow geometry (`shadow-2xl`), utility alphas (`bg-primary/90`) |
| `vrc-get-gui/components/ui/*.tsx` (shadcn/radix) | which tokens each component uses |
| react-toastify v11 defaults + the old UI's `--toastify-*` overrides (`app/globals.css`) | toast geometry (library defaults) and colors (remapped to app tokens) |

Resolved values below are what the browser (old UI) and gpui (new UI) both
paint: HSL/OKLCH sources go through the standard CSS conversion
(`palette.rs`), so a token's RGB is identical in both apps.

## Theme switching

The old UI writes its `theme` setting (`"system" | "light" | "dark"`, default
`"system"`) as a class on `<html>`; `.dark` forces dark, `.system` follows
`prefers-color-scheme: dark`. `ThemeMode` mirrors the three values, and
`ThemeState` resolves the effective palette from the mode plus the window's OS
appearance (`Window::appearance`, tracked through `observe_appearance`) — the
native counterpart of the media query.

## Color palette (`theme::palette::ColorPalette`)

Field names mirror the CSS variable names mechanically
(`primary_foreground` ↔ `--primary-foreground`). Dark values marked
`(= bg)`/`(= fg)`/`(= secondary-bg)` are the `.dark` intermediates
`--bg-color`, `--fg-color`, `--secondary-bg`.

### Semantic tokens (CSS variables)

| Token | CSS var | Light source | Light | Dark source | Dark |
| --- | --- | --- | --- | --- | --- |
| `background` | `--background` | `hsl(0 0% 100%)` | `#ffffff` | `hsl(240 10% 13%)` (= bg) | `#1e1e24` |
| `background_start` | `--background-start` | `hsl(190 7.89% 85.1%)` | `#d6dbdc` | `hsl(0 0% 3%)` | `#080808` |
| `background_end` | `--background-end` | `hsl(0 0% 100%)` | `#ffffff` | `hsl(10 8% 15%)` | `#292423` |
| `foreground` | `--foreground` | `hsl(240 10% 20%)` | `#2e2e38` | `hsl(240 10% 85%)` (= fg) | `#d5d5dd` |
| `card` | `--card` | `hsl(0 0% 100%)` | `#ffffff` | (= bg) | `#1e1e24` |
| `card_foreground` | `--card-foreground` | `hsl(240 10% 35%)` | `#505062` | (= fg) | `#d5d5dd` |
| `popover` | `--popover` | `hsl(0 0% 100%)` | `#ffffff` | (= bg) | `#1e1e24` |
| `popover_foreground` | `--popover-foreground` | `hsl(240 10% 20%)` | `#2e2e38` | (= fg) | `#d5d5dd` |
| `primary` | `--primary` | `hsl(240 5.9% 20%)` | `#303036` | (= fg) | `#d5d5dd` |
| `primary_foreground` | `--primary-foreground` | `hsl(0 0% 98%)` | `#fafafa` | `hsl(240 5.9% 15%)` (= primary-fg) | `#242429` |
| `secondary` | `--secondary` | `hsl(240 4.8% 95.9%)` | `#f4f4f5` | `hsl(240 3.7% 19%)` (= secondary-bg) | `#2f2f32` |
| `secondary_foreground` | `--secondary-foreground` | `hsl(240 5.9% 10%)` | `#18181b` | (= fg) | `#d5d5dd` |
| `muted` | `--muted` | `hsl(240 4.8% 95.9%)` | `#f4f4f5` | (= secondary-bg) | `#2f2f32` |
| `muted_foreground` | `--muted-foreground` | `oklch(0.556 0 0)` | `#737373` | `oklch(0.708 0 0)` | `#a1a1a1` |
| `accent` | `--accent` | `hsl(240 4.8% 95.9%)` | `#f4f4f5` | (= secondary-bg) | `#2f2f32` |
| `accent_foreground` | `--accent-foreground` | `hsl(240 5.9% 30%)` | `#484851` | (= fg) | `#d5d5dd` |
| `info` | `--info` | `hsl(207 90% 54%)` | `#2094f3` | `hsl(207 90% 54%)` | `#2094f3` |
| `info_foreground` | `--info-foreground` | `hsl(210 40% 98%)` | `#f8fafc` | `hsl(210 40% 90%)` | `#dbe6f0` |
| `success` | `--success` | `hsl(122 39% 49%)` | `#4cae4f` | `hsl(122 39% 49%)` | `#4cae4f` |
| `success_foreground` | `--success-foreground` | `hsl(210 40% 98%)` | `#f8fafc` | `hsl(210 40% 90%)` | `#dbe6f0` |
| `warning` | `--warning` | `hsl(52.15 100% 46.47%)` | `#edce00` | `hsl(52.15 100% 46.47%)` | `#edce00` |
| `warning_foreground` | `--warning-foreground` | `hsl(240 10% 13%)` | `#1e1e24` | `hsl(240 10% 13%)` | `#1e1e24` |
| `destructive` | `--destructive` | `hsl(0 84.2% 60.2%)` | `#ef4444` | `hsl(0 84.2% 60.2%)` | `#ef4444` |
| `destructive_foreground` | `--destructive-foreground` | `hsl(0 0% 98%)` | `#fafafa` | (= fg) | `#d5d5dd` |
| `border` | `--border` | `hsl(240 5.9% 90%)` | `#e4e4e7` | (= secondary-bg) | `#2f2f32` |
| `input` | `--input` | `hsl(240 5.9% 90%)` | `#e4e4e7` | (= secondary-bg) | `#2f2f32` |
| `ring` | `--ring` | `hsl(240 5.9% 10%)` | `#18181b` | `hsl(240 4.9% 83.9%)` | `#d4d4d8` |

The two OKLCH tokens are achromatic (chroma 0) and resolve through
`palette::oklch_achromatic`.

### Derived tokens (Tailwind utility alphas, not CSS variables)

The old UI expresses these through utility classes (`bg-black/80`,
`ring-ring/50`, …); they are resolved here so widgets never hardcode a color
or an alpha.

| Token | Old-UI source | Light | Dark |
| --- | --- | --- | --- |
| `derived_overlay` | dialog overlay `bg-black/80` | `#000000` @ 0.8 | `#000000` @ 0.8 |
| `derived_dialog_shadow` | `shadow-2xl` color `rgb(0 0 0 / 0.25)` | `#000000` @ 0.25 | `#000000` @ 0.25 |
| `derived_focus_ring` | `focus-visible:ring-ring/50` | `ring` @ 0.5 (`#18181b`) | `ring` @ 0.5 (`#d4d4d8`) |
| `derived_focus_ring_destructive` | destructive variant's ring tint | `destructive` @ 0.2 | `destructive` @ 0.4 |
| `derived_menu_destructive_focus` | menu item `focus:bg-destructive/10` / `/20` | `destructive` @ 0.1 | `destructive` @ 0.2 |
| `derived_toast_shadow` | toast shadow `0 4px 12px` in `--primary` @ 5% | `primary` @ 0.05 (`#303036`) | `fg` @ 0.05 (`#d5d5dd`) |
| `derived_default_shadow` | Tailwind default shadow color | `#000000` @ 0.1 | `#000000` @ 0.1 |
| `derived_shadow_xs` | `shadow-xs` color `rgb(0 0 0 / 0.05)` | `#000000` @ 0.05 | `#000000` @ 0.05 |
| `toast_info` | react-toastify `--toastify-color-info` — Info icon + strip (library default; the old UI's override is commented out) | `#3498db` | `#3498db` |
| `toast_warning` | react-toastify `--toastify-color-warning` — Warning icon + strip (likewise) | `#f1c40f` | `#f1c40f` |
| `toast_progress_stop_1`…`_6` | `--toastify-color-progress-light` — the `Normal` strip rainbow (not overridden; identical both themes) | `#4cd964`, `#5ac8fa`, `#007aff`, `#34aadc`, `#5856d6`, `#ff2d55` | same |

Toast kind mapping (the old UI's `--toastify-*` override block in
`app/globals.css`): the toast background/text are `background`/`foreground`
(`--toastify-color-light`/`--toastify-text-color-light`); a kind's color
appears only in its icon and the progress strip — Success `success`, Error
`destructive` (`--toastify-color-error`), Info `toast_info`, Warning
`toast_warning`; `Normal` has no icon and paints the rainbow strip.

## Metrics (`theme::metrics`, theme-independent)

### Spacing (`Spacing`) — Tailwind scale at a 16px root (0.25rem units)

| Token | Class | Value |
| --- | --- | --- |
| `sp_0_5` | `*-0.5` | 2px |
| `sp_1` | `*-1` | 4px |
| `sp_1_5` | `*-1.5` | 6px |
| `sp_2` | `*-2` | 8px |
| `sp_2_5` | `*-2.5` | 10px |
| `sp_3` | `*-3` | 12px |
| `sp_4` | `*-4` | 16px |
| `sp_5` | `*-5` | 20px |
| `sp_6` | `*-6` | 24px |
| `sp_8` | `*-8` | 32px |
| `h_4` / `h_6` / `h_7` / `h_8` / `h_9` / `h_10` | `h-4`…`h-10` | 16 / 24 / 28 / 32 / 36 / 40px |
| `h_px` | `h-px` | 1px |
| `size_2` / `size_3` / `size_3_5` / `size_4` | `size-2`, `size-3`, `size-3.5`, `size-4` | 8 / 12 / 14 / 16px |
| `ring_width` | `ring-[3px]` | 3px |
| `max_w_3xl` | `max-w-3xl` (dialog panel) | 768px (48rem) |
| `min_w_8rem` | `min-w-[8rem]` (menu panel) | 128px |
| `select_trigger_min_w` | `min-w-[12.5rem]` (select trigger) | 200px |
| `menu_side_offset` | radix `sideOffset` 4 (dropdown menu) | 4px |

Toast geometry (react-toastify v11 defaults, `--toastify-*` variables):

| Token | Variable | Value |
| --- | --- | --- |
| `toast_width` | `--toastify-toast-width` | 320px |
| `toast_min_height` | `--toastify-toast-min-height` | 64px |
| `toast_padding` | `--toastify-toast-padding` | 14px |
| `toast_offset` | `--toastify-toast-bottom/right` | 16px |
| `toast_stack_gap` | stacked-toast margin | 16px |
| `toast_progress_height` | `.Toastify__progress-bar--wrp` height | 5px |
| `toast_icon_width` / `toast_icon_margin` | `.Toastify__toast-icon` width / margin-inline-end | 22px / 10px |
| `toast_close_inset` | `.Toastify__close-button` top/right | 6px |
| `toast_close_width` / `toast_close_height` | `.Toastify__close-button > svg` | 14px / 16px |

### Radii (`Radii`)

| Token | Source | Value |
| --- | --- | --- |
| `lg` | `--radius: 0.75rem` / `rounded-lg` | 12px |
| `md` | `--radius-md: calc(var(--radius) - 2px)` / `rounded-md` | 10px |
| `sm` | `--radius-sm: calc(var(--radius) - 4px)` / `rounded-sm` | 8px |
| `checkbox` | `rounded-[4px]` | 4px |
| `toast` | `--toastify-toast-bd-radius` | 6px |
| `full` | `rounded-full` | 9999px |

### Typography (`Typography`) — Tailwind text scale

| Token | Class | Value |
| --- | --- | --- |
| `xs` | `text-xs` | 12px |
| `sm` | `text-sm` | 14px |
| `base` | `text-base` | 16px |
| `lg` | `text-lg` | 18px |
| `xl` | `text-xl` | 20px |
| `x2l` | `text-2xl` | 24px |

The old UI uses `system-ui` everywhere (`--font-sans`); family selection lives
with gpui's text system, sizes live here.

### Shadows (`Shadows`) — geometry only; color comes from palette tokens

| Token | Tailwind / source | Offset | Blur | Spread |
| --- | --- | --- | --- | --- |
| `xs` | `shadow-xs` (`0 1px 2px 0`) | (0, 1) | 2 | 0 |
| `sm` | `shadow-sm` (`0 1px 3px 0`) | (0, 1) | 3 | 0 |
| `md` | `shadow-md` (`0 4px 6px -1px`) | (0, 4) | 6 | −1 |
| `x2l` | `shadow-2xl` (`0 25px 50px -12px`) | (0, 25) | 50 | −12 |
| `toast` | toast override `0 4px 12px` | (0, 4) | 12 | 0 |

### Effects (`Effects`) — utility alphas and opacities

| Token | Old-UI source | Value |
| --- | --- | --- |
| `disabled_opacity` | `disabled:opacity-50` | 0.5 |
| `hover_solid_alpha` | `hover:bg-primary/90` (same /90 on the other solid variants) | 0.9 |
| `hover_secondary_alpha` | `hover:bg-secondary/80` | 0.8 |
| `hover_ghost_dark_alpha` | `dark:hover:bg-accent/50` | 0.5 |
| `hover_destructive_ghost_alpha` | `hover:bg-destructive/10` | 0.1 |
| `hover_text_soft_alpha` | `hover:text-success/70` | 0.7 |
| `hover_border_soft_alpha` | `hover:border-success/70` | 0.7 |
| `input_dark_bg_alpha` | `dark:bg-input/30` | 0.3 |
| `input_dark_hover_alpha` | `dark:hover:bg-input/50` | 0.5 |
| `button_shadow_alpha` | `shadow-<color>/50` tint | 0.5 |
| `hidden_row_bg_alpha` | `bg-secondary/50` (hidden-packages disclosure row) | 0.5 |
| `hidden_row_hover_bg_alpha` | `hover:bg-secondary/70` | 0.7 |
| `zebra_row_bg_alpha` | `[even_of_…]:bg-secondary/30` (table zebra rows) | 0.3 |
| `row_muted_opacity` | `opacity-50` (uninstalled row, package id) | 0.5 |
| `muted_text_alpha` | `text-muted-foreground/70` ("none" placeholder) | 0.7 |
| `soft_border_alpha` | version trigger border tint (old `border-input` at half `border`) | 0.5 |
| `toast_progress_bar_alpha` | `.Toastify__progress-bar` layer opacity | 0.7 |
| `toast_progress_trail_alpha` | `--toastify-color-progress-bgo` (trail layer opacity) | 0.2 |
| `toast_close_opacity` | `.Toastify__close-button--light` | 0.3 |
| `toast_close_opacity_hover` | …hover/focus | 1.0 |

## Platform difference: shadow bleed

Browsers clip an element's outer shadow at its border box, so a
transparent/semi-transparent fill shows the *unshaded* page underneath. gpui
paints the shadow behind the element's **full bounds**, so the same fill
composites over the *shaded* page — e.g. the select trigger (`bg-transparent
shadow-xs` light) and the unchecked checkbox interior land on
`page × (1 − shadow_alpha)` instead of the bare page color.

The widgets stay faithful to the old UI's classes (the shadow token is
applied exactly where the old UI applies it); the headless pixel tests
compute the shadow-aware expectation with the source-over helper
`widgets::test_support::over(base, top)`. This is the only known platform
divergence in the kit; #012+ parity work should expect it around any
shadowed, translucent surface.

## Keyboard-navigation parity

Reference behavior: the radix components under `vrc-get-gui/components/ui/`.

| Widget | Parity |
| --- | --- |
| Button | Enter/Space activate (gpui's native keyboard click on the focused element); `focus-visible` ring maps to the old `focus-visible:` styles. |
| Dialog | Escape closes (bubbles through the focused panel handle); outside click closes; clicks inside the panel do not. The focus trap is host-managed (focus the panel handle when opening). |
| Dropdown / context menu / select menu | The open dropdown/select trigger keeps focus: ArrowDown opens it; Down/PageUp/Home then focus the first enabled item and Up/PageDown/End the last (radix's FIRST/LAST keys). On an item: Up/Down move between **enabled** items (wrapping, skipping disabled), Home/End jump to the ends, Enter/Space activate the focused item, Escape closes. Picking or Escape returns focus to the trigger; the context menu has no trigger of its own (its host owns that region). |
| Select trigger | Enter/Space/ArrowDown open; ArrowDown while open focuses the first option (radix moves focus onto the menu's first item); Escape closes; items behave as above. |
| Checkbox | role `CheckBox`; click toggles; Enter/Space activate through gpui's native keyboard click. |
| Toast | Clicking anywhere on the toast closes it (`closeOnClick` parity). react-toastify stops propagation on the close button; gpui bubbles clicks to ancestors, so a close click also reaches the toast handler — closing twice by id is a host no-op. The close button is focusable (the library's is a `<button>`; hosts pass a `FocusHandle`): Enter on it closes. |
| Progress | `Role::ProgressIndicator` (radix `role="progressbar"`), non-interactive — no keyboard behavior there. |
| Reorder list | Drag via the pointer sensor only — the old UI's dnd-kit setup has no keyboard reorder, so the kit intentionally has none. |

## Residuals for #012+ (no gpui equivalent yet)

- `leading-none` on labels (line-height control) and the `uppercase` text
  transform on solid buttons (the kit uppercases in Rust — same visual
  result, but not a style-level transform).
- Icon system: the select chevron (`size-4 opacity-50`) renders without
  its glyph until the kit grows an icon set (the toast kind icons and the
  close `×` do render — inline svgs built from react-toastify's own path
  data).
- Menu parts and positioning: the kit's menu panel covers the base
  dropdown/select menu (items + destructive tint); the radix menu
  primitives (`Label`, `CheckboxItem`/`RadioItem`) and clamping the
  anchored menu to the available height are not built yet — #012+ picks
  them up as its screens need them.
- `scroll-area.tsx` styling (custom scrollbar track/thumb colors) — gpui's
  scrollbar theming is internal.
- Open/close and toast animations (radix `@radix-ui/react-*` transitions,
  react-toastify keyframes): the kit renders states, not animations.
- The dialog's 200ms fade/zoom entry transition.
- Text `Input` (`components/ui/input.tsx`): the old settings screen uses
  it for disabled value displays and the environment-variable editor
  (inside its `ReorderableList`). An editable field needs gpui's
  entity-level text-input integration (IME, cursor, selection) — #012+
  screen work; the styling tokens it needs (`h-9`, `rounded-md`,
  `border-input`, `bg-transparent`, `px-3 py-2`, `text-sm`, `shadow-xs`,
  `disabled:opacity-50`) already exist in the kit.
- Drag-ghost content: gpui's drag ghost is a separate `'static` entity —
  the kit's ghost is a token-styled chip showing the dragged item's
  label; the old UI's dnd-kit overlays the row's real content. #012+
  deepens the ghost once screens need it.