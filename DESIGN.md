# Design

## Theme
Product register. The panel follows OpenIDEA's theme through host CSS variables (`--openidea-*`) and falls back to a dark palette. Light mode swaps the surface, border, and text tokens.

## Color
Restrained. One accent (`--panel-green`) for primary actions, live state, and focus rings. Semantic tokens: `--panel-danger` for destructive actions, `--panel-warn` for pending states, `--panel-muted` and `--panel-quiet` for secondary text.

Tokens are declared in OKLCH with an sRGB hex fallback. Dark neutrals share hue 255 with low chroma; the accent sits at `oklch(0.8 0.14 158)`. Control borders use `--panel-border` (3:1 or more on the surface); hairlines use `--panel-divider`. Dialogs (ADB Result, Configure Android Environment, emulator forms) use the same header, meta, and monospace output treatment as the panel.

## Typography
System UI stack at 13px (`--openidea-font-ui`). Labels and metadata at 11px to 11.5px. Mono stack (`--openidea-font-mono`) for modules, variants, ADB commands, and file paths. Headings are sentence case.

## Layout
13px to 14px section padding, 6px to 10px control gaps, 8px radius on inset surfaces. Lists and status rows use `--panel-row` with a 1px `--panel-divider` border. Sections are separated by a top border, not cards. The panel heading is a 36px bar with a 20px mark.

## Components
- Section headers: chevron and sentence-case title, then right-aligned meta and the section action. Meta is state or count, never decoration: a `.section-state` dot for the device connection and a `.section-count` pill for emulators, layouts, and commands. No numbered prefixes.
- Buttons: 30px control height (31px selects and inputs), 26px in headers and rows, 24px for icon buttons. `.primary` for the section action. Hover brightens, focus adds a 2px accent ring, disabled drops to 50% opacity, busy shows a spinner.
- Inset rows: 8px radius card with a 26px `.panel-tile`, label, value, and trailing action. Used for emulators, apksim state, logcat, and history. Row actions are muted until hover or focus; destructive icon buttons fade in on hover and stay visible on touch.
- Histories: flat rows inside a bordered scroll region, with a 6px hover radius instead of dividers. Layout records show the tile, name, and time; commands show the mono command and a Run action.
- Status line: an inline row between sections with an accent dot, not a floating toast.
- Empty states: one sentence that names the next action.
- Status dots: 6px, accent for running, warning for pending, muted for idle.
