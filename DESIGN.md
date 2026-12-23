---
name: SerLink
description: A private Markdown brain drawn as a printed star atlas, where every note is a catalogued entry of the sky.
colors:
  chart-blue: "#0e1a2b"
  chart-blue-deep: "#0b1624"
  plate: "#13223a"
  plate-soft: "#182a44"
  well: "#0a1422"
  hover-wash: "rgba(216, 225, 234, 0.055)"
  rule: "rgba(143, 170, 204, 0.15)"
  rule-strong: "rgba(143, 170, 204, 0.28)"
  coordinate-grid: "rgba(143, 170, 204, 0.085)"
  ink: "#d8e1ea"
  ink-bright: "#f3f6f9"
  ink-muted: "#a6b5c7"
  ink-faint: "#8092a8"
  reading-ink: "#c9d4e0"
  star-gold: "#e0c36a"
  star-gold-bright: "#f0d78a"
  gold-ink: "#1b1505"
  gold-wash: "rgba(224, 195, 106, 0.12)"
  gold-rule: "rgba(224, 195, 106, 0.45)"
  signal-teal: "#7fd6c2"
  signal-amber: "#f0a35e"
  signal-coral: "#f08a7a"
  coral-wash: "rgba(240, 138, 122, 0.12)"
  hue-gold: "#e0c36a"
  hue-blue-white: "#8fb8ff"
  hue-orange: "#f08a64"
  hue-violet: "#b9a3ff"
  hue-teal: "#7fd6c2"
  hue-rose: "#ff9db0"
  hue-white: "#d8e1ea"
  hue-lime: "#c7d96b"
  hue-root: "#f4e4b0"
  void: "#060b15"
  void-mid: "#0b1525"
  void-rim: "#14233b"
typography:
  display:
    fontFamily: "Bodoni Moda, Didot, Bodoni 72, Georgia, serif"
    fontSize: "40px"
    fontWeight: 600
    lineHeight: 1.1
    letterSpacing: "-0.01em"
  headline:
    fontFamily: "Bodoni Moda, Didot, Bodoni 72, Georgia, serif"
    fontSize: "26px"
    fontWeight: 600
    lineHeight: 1.25
    letterSpacing: "0em"
  title:
    fontFamily: "system-ui, -apple-system, Segoe UI, Roboto, Helvetica Neue, Arial, sans-serif"
    fontSize: "18px"
    fontWeight: 650
    lineHeight: 1.25
    letterSpacing: "-0.015em"
  body:
    fontFamily: "system-ui, -apple-system, Segoe UI, Roboto, Helvetica Neue, Arial, sans-serif"
    fontSize: "16px"
    fontWeight: 400
    lineHeight: 1.72
  ui:
    fontFamily: "system-ui, -apple-system, Segoe UI, Roboto, Helvetica Neue, Arial, sans-serif"
    fontSize: "13.5px"
    fontWeight: 400
    lineHeight: 1.35
  label:
    fontFamily: "system-ui, -apple-system, Segoe UI, Roboto, Helvetica Neue, Arial, sans-serif"
    fontSize: "11px"
    fontWeight: 650
    letterSpacing: "0.12em"
  editor:
    fontFamily: "ui-monospace, SFMono-Regular, JetBrains Mono, Cascadia Code, Menlo, Consolas, monospace"
    fontSize: "13.5px"
    fontWeight: 400
    lineHeight: 1.8
rounded:
  chip: "3px"
  sm: "4px"
  md: "6px"
components:
  button:
    backgroundColor: "{colors.plate-soft}"
    textColor: "{colors.ink}"
    typography: "{typography.ui}"
    rounded: "{rounded.sm}"
    padding: "0 14px"
    height: "34px"
  button-primary:
    backgroundColor: "{colors.star-gold}"
    textColor: "{colors.gold-ink}"
    rounded: "{rounded.sm}"
    padding: "0 14px"
    height: "34px"
  button-primary-hover:
    backgroundColor: "{colors.star-gold-bright}"
  button-ghost:
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.sm}"
    padding: "0 14px"
    height: "34px"
  button-ghost-hover:
    backgroundColor: "{colors.hover-wash}"
    textColor: "{colors.ink}"
  icon-button:
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.sm}"
    size: "32px"
  icon-button-active:
    backgroundColor: "{colors.gold-wash}"
    textColor: "{colors.star-gold}"
  input-field:
    backgroundColor: "{colors.well}"
    textColor: "{colors.ink}"
    rounded: "{rounded.sm}"
    padding: "0 13px"
    height: "42px"
  search-box:
    backgroundColor: "{colors.well}"
    rounded: "{rounded.sm}"
    padding: "0 10px"
    height: "36px"
  tag:
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.chip}"
    padding: "0 8px"
    height: "24px"
  tag-hover:
    backgroundColor: "{colors.gold-wash}"
    textColor: "{colors.star-gold-bright}"
  tree-row:
    textColor: "{colors.ink-muted}"
    typography: "{typography.ui}"
    rounded: "{rounded.sm}"
    padding: "0 10px"
    height: "30px"
  tree-row-active:
    backgroundColor: "{colors.gold-wash}"
    textColor: "{colors.ink-bright}"
  note-card:
    textColor: "{colors.ink-bright}"
    rounded: "0px"
    padding: "14px 12px"
  overlay-card:
    backgroundColor: "{colors.plate}"
    rounded: "{rounded.md}"
    padding: "22px 24px 18px"
---

# Design System: SerLink

## Overview

**Creative North Star: "The Printed Star Atlas"**

SerLink is a working instrument drawn as a celestial chart. The ground is chart blue with a quiet, static star field (painted once by `paintSky()` in atlas.js), text is printed in cool ink, and star gold marks where you are and what you can do. Every top-level folder is a constellation with its own star hue. The same hue follows a note through the tree, the list cards, the inspector's link chart and the graph, so place is legible by colour before it is read.

The chrome is dense and quiet, built for long night sessions: thin 1px rules instead of boxes, tonal steps instead of shadows at rest, small corners, system sans for everything you operate, mono for codes and the editor. A Bodoni Moda display voice is reserved for titles, the printed-atlas engraving on top of a practical tool. The one place the world opens up is the graph, a canvas galaxy that the user returns to "the way one looks at the sky": a parallax star field, spiral-arm dust around a warm core, a nebula per folder, haloed stars and constellation lines in folder hue.

The world explicitly rejects the incumbent it replaced: a neutral grey notes app with a violet accent.

**Key Characteristics:**
- Chart-blue ground with a static, low-contrast star field (dim pin-prick stars, a faint dust band, two or three soft clouds) behind the main column and the login. No grid: reading comes first.
- Star gold as the single interaction voice: selection, primary action, links, caret, focus.
- One star hue per top-level folder, shared by every surface that shows a note.
- No catalog codes on notes: the owner removed them (2026-12-16). A note is named by its title and placed by its star colour.
- Bodoni Moda only for titles; system sans for UI; mono for codes, paths, status and the editor.
- Flat, ruled chrome; soft ambient shadow only on floating layers.
- The graph is a slowly turning galaxy that stops turning under reduced motion.

## Colors

A deep chart-blue night printed in cool ink, lit by one gold star and a small catalogue of stellar hues.

### Primary
- **Star Gold** (star-gold): the interaction voice. Primary buttons, the active tree row's code, active nav and view-switch states, wikilinks and links (in its brighter tint), list markers, blockquote rule, caret, text selection, focus outlines, the brand mark, the loading mark and the current note in the inspector chart. Its washes (gold-wash at 12%, gold-rule at 45%) carry selected backgrounds and accent borders.
- **Bright Star Gold** (star-gold-bright): link text and hover state of gold elements.
- **Gold Ink** (gold-ink): the near-black brown printed on a gold button.

### Secondary
- **Constellation Hues** (hue-gold, hue-blue-white, hue-orange, hue-violet, hue-teal, hue-rose, hue-white, hue-lime): roughly the stellar classes, tuned for the blue ground. Top-level folders receive them in alphabetical order (es locale), cycling after eight; unknown folders fall back to a hash. They colour the tree star, card stars, inspector chart links and dots, graph stars, nebulae, constellation lines and the graph legend.
- **Root Star** (hue-root): pale gold for notes at the vault root; in the graph they form the core.

### Tertiary
- **Signal Teal** (signal-teal): saved state in the status bar, success toasts.
- **Signal Amber** (signal-amber): unsaved (dirty) state.
- **Signal Coral** (signal-coral): errors, destructive buttons and icons (with coral-wash behind).

### Neutral
- **Chart Blue** (chart-blue): the app ground and top bar.
- **Deep Chart Blue** (chart-blue-deep): sidebar, inspector and status bar, one step darker than the ground.
- **Plate** (plate): raised surfaces that float: login card, modals, palette, search results, suggest list, toasts.
- **Soft Plate** (plate-soft): default button fill and token rows.
- **Well** (well): inputs, search box, view switch, code blocks; the lowest tone.
- **Ink** (ink), **Bright Ink** (ink-bright), **Muted Ink** (ink-muted), **Faint Ink** (ink-faint): body text, titles and current items, secondary labels and inactive rows, codes/counts/placeholders.
- **Reading Ink** (reading-ink): rendered note prose, a half-step softer than ink for long reading.
- **Rules** (rule, rule-strong): every divider and control border; the strong rule outlines floating cards and inputs.
- **Coordinate Grid** (coordinate-grid): hairline axes inside the inspector link chart only.
- **Void** (void, void-mid, void-rim): the graph's sky, a radial fall from void-rim at the centre through void-mid to void at the edge.

Note: hue-gold equals star-gold, hue-teal equals signal-teal and hue-white equals ink in value. The first folder alphabetically therefore wears the selection gold; this is how the build ships.

### Named Rules
**The One Star Rule.** Star gold is the only interaction colour. Anything selected, current, linkable or primary is gold; constellation hues say where a note lives and signal colours report state; the one interactive exception is coral, which marks destructive actions.

**The Constellation Rule.** A folder's hue comes from `hueFor()` in `web/atlas.js` and nowhere else. Any surface that shows a note's place shows it in that hue, so a folder reads as the same colour in the tree, the crumbs, the cards, the inspector and the sky.

## Typography

**Display Font:** Bodoni Moda, self-hosted woff2 (SIL OFL), weights 400-900 (with Didot, Bodoni 72, Georgia)
**Body Font:** system-ui stack (with -apple-system, Segoe UI, Roboto, Helvetica Neue, Arial)
**Label/Mono Font:** ui-monospace stack (SFMono-Regular, JetBrains Mono, Cascadia Code, Menlo, Consolas)

**Character:** A high-contrast engraved Didone for titles, as on the plates of a printed atlas, over a neutral system sans that stays out of the way during work, with mono for everything that is a code or a coordinate.

### Hierarchy
- **Display** (Bodoni Moda 600, 40px, 34px under 900px, 1.1): note H1 in the preview and list-view titles (Recientes, etiquetas).
- **Headline** (Bodoni Moda 600, 26px): note H2, with a 1px rule beneath. Bodoni also sets the login title (30px), modal titles (24px) and the brand name (21px).
- **Title** (sans 650, 18px; 15px for H4 in muted ink): H3 and H4 inside notes. Card titles are sans 600 at 15px.
- **Body** (sans 400, 16px, 1.72): rendered note prose in reading ink, measure capped at 72ch in preview-only mode.
- **UI** (sans 13-14px, weights 400/560/600): tree rows, nav, buttons (13px, 560), inputs, inspector lists. Base document size is 14px.
- **Label** (sans 650, 11px, 0.12em, uppercase): sidebar block heads (NOTAS, ETIQUETAS), inspector head (DETALLES), palette groups and table headers (12px, 0.06em).
- **Editor** (mono 400, 13.5px, 1.8): the Markdown source, measure capped at 84ch in edit-only mode.

### Named Rules
**The Engraving Rule.** Bodoni Moda sets titles only: H1, H2, view, modal, login and brand. Everything operable, every H3 and below, and every UI numeral (counts, codes, metadata, status) is sans or mono. A dated note title such as a diary entry is still a title and stays in Bodoni.

**The Catalogue Rule.** Paths, counts, keys and status are mono with tabular figures. If it is an identifier rather than a word, it is mono.

## Layout

A three-column instrument at full height (100dvh): sidebar 280px, flexible main column, inspector 300px. The main column stacks a 52px top bar (crumbs and note actions), a 44px toolbar (formatting tools and a view switch), the editor area and a 30px mono status bar. Sidebar, inspector and status bar sit one tone darker than the main ground, which alone carries the star field.

The editor splits 1:1 between source and preview by default; edit-only and preview-only modes centre the text with fluid side padding that caps the measure at 84ch and 72ch. List views centre in an 820px column (48px top padding). Spacing is a tight hand-set rhythm around 4-14px in chrome (row heights 24/30/32/34/36px, block padding 8-16px) and roomier in reading (paragraph gap 15px, H2 top margin 40px).

Responsive behaviour: at 1180px the inspector becomes a right drawer over a scrim; at 900px the sidebar becomes a left drawer (max 300px or 86vw), split view collapses to one pane, the menu button appears, and tree and nav rows grow to 36px touch height; at 620px crumbs keep only the current item, the view switch hides and the graph search wraps to its own line.

## Elevation & Depth

Depth is tonal at rest: well below the ground, chart blue as ground, deep chart blue for side panels, plate and soft plate for raised controls. Lines are 1px rules, never boxes with shadow. Shadows appear only on layers that float above the page: overlay cards, popovers, toasts, the graph's glass panels and the mobile drawers. The graph panels add a 6px backdrop blur over the canvas. In the canvas, depth comes from light rather than shadow: three parallax star layers, additive star halos and nebula glows.

### Shadow Vocabulary
- **Float** (`box-shadow: 0 18px 50px rgba(2, 6, 14, 0.55)`): login card, modals, command palette, search results, suggest list.
- **Float Small** (`box-shadow: 0 6px 18px rgba(2, 6, 14, 0.45)`): toasts, graph glass panels, graph tooltip.
- **Drawer** (`box-shadow: 20px 0 60px rgba(2, 6, 14, 0.5)` left, `-20px 0 50px rgba(2, 6, 14, 0.5)` right): sidebar and inspector as mobile drawers.

### Named Rules
**The Flat Chart Rule.** Anything that lives in the page is flat and ruled. Only what floats above the page casts a shadow, and the shadow is soft, dark blue and ambient.

## Shapes

Small, printed corners. 3px for chips (tag, kbd, view-switch segments, inline code), 4px for controls (buttons, icon buttons, inputs, rows, code blocks, toasts, graph panels), 6px for floating cards (login, modal, palette, search results). Circles are reserved for stars: tree and card stars, the brand chip, the loading mark, avatars and toast dots. Rules are 1px solid; dashed 1px lines mean something provisional or structural: tree guides, horizontal rules, missing wikilinks, the inspector chart's orbit rings and its incoming links.

The contract proposed 3-4px throughout; the build uses 6px on floating cards, and that is what is recorded.

## Components

### Buttons
Compact and printed, with a visible rule.
- **Shape:** gently squared (4px), 34px tall, 42px on the login.
- **Default:** soft plate fill, strong rule border, ink text, sans 13px weight 560; hover lifts to a lighter blue (#1f3453) and a brighter border; active nudges down 1px.
- **Primary:** star gold fill and border with gold ink text; hover to bright gold.
- **Ghost:** transparent, muted ink; hover adds the hover wash and ink text. A tiny ghost (28px, 12px text) serves footer actions.
- **Danger:** coral wash, coral border at 40%, pale coral text.
- **Icon buttons:** 32px square (30px in the toolbar, 26px tiny, 36px on mobile), muted ink, hover wash; active state gold on gold wash; the accent-ghost variant (new note) is gold-ruled at rest.
- **Focus:** 2px star-gold outline offset 1px on every interactive control; inputs instead shift the border to gold and add a 3px gold-wash ring.

### Chips
- **Tag:** 24px, 1px rule border, 3px corners, muted ink with a mono count in faint ink; hover turns gold (text, wash and border).
- **Status chip (token current):** mono 10.5px uppercase at 0.06em, gold rule and gold text.
- **Plus label:** sans 10.5px, gold rule and gold text, beside the user name.
- **Storage bar (status bar, left):** 72x4px track with used and total in mono; gold, orange from 80%, coral when full. Hover or click opens its breakdown: a plate popover with a split bar in folder hues, folders by size and the three largest notes.
- **Plan panel:** 500px card. A drawn sky on top shows two constellations joined by a gold bridge (the bridge draws itself once), then the title, a Gratis/Plus table with Plus in gold, one wide gold action and the payment terms in small muted text. Entry points: the gold-ruled row above the account, the Plus label and the breakdown.

### Cards / Containers
- **Note card (list views):** not a box but a ruled catalogue entry: full width, 14px 12px padding, a 1px rule beneath, no radius. Star in folder hue, sans 15px title, mono path and a two-line snippet indented 16px. Hover adds a 6% gold wash and turns the title bright gold.
- **Overlay card:** plate fill, strong rule border, 6px corners, Float shadow, 22px 24px padding, Bodoni title at 24px, entering with a 160-180ms pop.
- **Inspector sections:** stacked and ruled, 16px top padding, sans 12.5px section heads with mono counts.

### Inputs / Fields
- **Style:** well fill, strong rule border (search box uses the normal rule), 4px corners, 36-42px tall, faint-ink placeholder.
- **Focus:** border turns gold (gold-rule on the search box) with a 3px gold-wash ring; no outline.
- **Error:** coral text line below the field (login).

### Navigation
- **Sidebar:** brand row (Bodoni 21px name beside a circular gold logo chip), search box with a Ctrl+K kbd, quick nav (Recientes, Grafo, Diario de hoy) as 32px rows with 16px line icons, then the NOTAS tree and the ETIQUETAS cloud under label heads, and a footer with user and ghost actions.
- **Tree:** 30px rows; folders in ink weight 560 with a rotating chevron (150ms); children indented 14px behind a dashed guide; each note row shows its star in folder hue (75% opacity, full when active). Active row: gold wash, bright ink.
- **Crumbs:** faint ink with a gold root mark, separators at 60%, current item bright ink 600.
- **View switch:** segmented 30px by 26px buttons in a well, active segment gold on gold wash.
- **Command palette:** 640px plate card at 11vh, 52px input row with a gold search icon, grouped results with mono subpaths and keys.

### Inspector Link Chart (signature)
A small orbital chart at the top of the inspector: the current note at the centre in gold with a gold-wash halo, dashed orbit rings, linked notes as dots in their folder hue with a white hairline, outgoing links solid and incoming links dashed in hue at 55%. Dots grow to r 5 on hover or focus.

### Galaxy Graph (signature)
A full-bleed canvas on the void gradient. Constellations (one per top-level folder) are placed along two spiral arms; root notes form the warm core. Layers, back to front: three parallax depths of background stars tinted warm, blue-white or white; spiral-arm dust in warm and cool motes that turns with the galaxy; a warm radial core; one nebula per constellation centred on its stars; constellation lines (same-folder links in folder hue at 26%, cross-folder links in ink at 7%); star sprites with a white core and a coloured corona, twinkling gently; sans 11.5px labels placed greedily by degree with a dark text shadow. Hover rings the star in gold, lights its links gold and dims the rest. Over the canvas float glass panels (title, filter, zoom controls, legend of constellations) with a 6px blur and Float Small shadow. The galaxy turns very slowly and twinkles; both stop under prefers-reduced-motion.

## Do's and Don'ts

### Do:
- **Do** take every folder colour from `hueFor()` and show it wherever a note's place is shown (tree star, crumb chip, card star, inspector chart, graph).
- **Do** keep star gold as the one interaction voice: selection, current item, primary action, links, caret and focus.
- **Do** reserve Bodoni Moda for titles (H1, H2, view, modal, login, brand) and keep H3 and below in sans.
- **Do** separate with 1px rules and tonal steps; give shadows only to layers that float.
- **Do** keep UI transitions at 100-250ms on the shared ease-out curve (cubic-bezier(0.22, 1, 0.36, 1)) and let reduced motion stop the galaxy's spin and twinkle.
- **Do** keep the static star field behind the main column and login (never animated, never brighter than faint), with no coordinate grid behind text, and the void gradient behind the graph.

### Don't:
- **Don't** introduce a second interaction accent or a neutral grey ground; the violet-accent grey UI this world replaced is the anti-reference.
- **Don't** add catalog codes (such as `SIS 003`) to notes anywhere, and don't place an uppercase tracked label above a note or view title; labels head lists and panels.
- **Don't** set UI controls, counts, codes, metadata or status in Bodoni Moda.
- **Don't** give in-page surfaces (cards, rows, inspector sections) a drop shadow or a radius above 4px.
- **Don't** load fonts, icons or scripts from a third party; Bodoni Moda ships self-hosted from `web/fonts/` and icons live in the inline SVG sprite.
- **Don't** write the brand any other way: it is always SerLink (capital S and L), in Bodoni beside the gold logo chip.
- **Don't** colour a folder by hand or by a second palette; unknown folders fall back to the hash in `web/atlas.js`.

## Public landing (updated 2026-12-19)

The logged-out `/` is a Persuade surface inside this world (contract: `.impeccable/surfaces/web-home-js.md`). The first screen is the sample galaxy edge to edge, with the H1 (`clamp(42px, 6vw, 84px)`) floating over it: stars sit beside the title on wide screens and below it at 820px or less (`insetLeft` / `insetTop` in GraphView). Below it: the lead sentence in Bodoni, the app mock with sample notes, the three connection steps (tabs: link or MCP command), a one-line close and the footer. The only call to action is "Iniciar sesión" in the bar.

## Logo (2026-12-19)

A spiral galaxy that draws the S of SerLink: two arms, a four-point star at the core and a round star at each tip, always in a single colour (star gold on chart blue). Sources: `web/logo.svg` (bare), `web/icon.svg` (on ground) and the `#i-logo` symbol in `web/index.html`; change all three together, plus `apple-touch-icon.png` and `og.png`.

## Brains and sharing (2026-12-20)

- **Brain switcher**: first thing in the sidebar, under the logo. A full-width `--bg-elev` button with the brain name (13.5px/600) and, for shared parts, a muted second line ("de Ana · lectura"). Opens a popover in the same surface as the storage breakdown: groups "Tus cerebros", "Compartido contigo", "Lo que compartes", then actions. The current brain carries a gold dot with a small glow, the same star as the graph.
- **Share dialog**: a `.modal` with a segmented control (this note / its folder / whole brain), checkbox rows (`.switch-row`: bold label plus a muted line that says the consequence), the public link in a `.token-box`, a people list and two invite buttons. Destructive "Dejar de compartir" asks for a second click instead of a second modal.
- **Read-only**: reading something you cannot edit hides the editor, the toolbar and the creation buttons; the note shows as the preview only. Visitors without an account see "Iniciar sesión" where the account sits.
- **Bridges**: an inspector section, "Une con otros cerebros", with a select and "Unir". In the graph the other brain is one more constellation.
- **Constellation image** (`/c/{id}.png`, 1200×630, tiny-skia): the graph palette over the chart-blue sky, spiral dust, one soft nebula per folder, stars sized by links. Never any text.
