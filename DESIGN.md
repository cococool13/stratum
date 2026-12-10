# Stratum design system

This is how Stratum looks and moves: the marketing site in `site/`, and the token contract the GUI should follow. The reasoning behind each direction and the Construct Canopy mapping are in [docs/design/DIRECTION.md](docs/design/DIRECTION.md).

Source of truth for tokens: [`site/src/data/directions.json`](site/src/data/directions.json). The tables below are copied from it. If they ever disagree, the JSON wins, and `npm run contrast` checks the JSON.

## Directions

There are three directions. Each one sets the same token names, so every component works in all three. The page switches between them live (nav switcher, or ⌘K then "direction"). The choice is saved in `localStorage` under `stratum.direction`. Oxide Haze is the default.

| | Oxide Haze (default) | Moon Haze | Shrine Gate |
|---|---|---|---|
| Scheme | dark hero, bone paper | light throughout | dark throughout |
| Ground ladder | #232836, #3A404E, #747883, #A19D98, #E2D8C7 | #232836, #3A404E, #747883, #A19D98, #E2D8C7 | #10121E, #2D1827, #7C2D32, #C57B71, #E2D3CE |
| Signal | #7C2D32 fill, #C57B71 text on dark, #E2D3CE on fill | none; ink #232836 carries emphasis | #7C2D32 fill, #C57B71 text, #E2D3CE ink |
| Far plate texture | film grain, 5% lightness | film grain, 5% lightness | 18 px RGB phosphor triad, 2% grain |
| Scanlines | 18 px, only on `.telemetry` surfaces | none | 18 px triad everywhere the shader runs |

### Who owns each hue

The rule is one signal colour per direction, with a job, never used as decoration.

- **#7C2D32 (oxide)** marks danger and commitment: Tier 4 chips, `::selection`, the focus ring on paper, the hot line in a terminal. It never fills a large area.
- **#C57B71** is the signal as text on dark grounds (4.51:1 on #232836, 5.72:1 on #10121E). It is also the focus ring on dark grounds.
- **#E2D3CE** is the ink on signal fills.
- **Moon Haze has no signal hue.** Emphasis comes from ink weight (#232836 on #E2D8C7), and Tier 4 uses a solid ink chip.

## Token reference

Every token is a CSS custom property, `--<name>`. `applyDirection()` in `site/src/lib/direction.tsx` writes them onto `:root`. Sections pick one of two grounds, `.g-paper` or `.g-deep`, and each ground maps the global tokens onto local ones (`--fg`, `--fg-2`, `--fg-3`, `--line`, `--accent`, `--focus-ring`, `--ground`). Components only read the local names.

| Token | Oxide Haze | Moon Haze | Shrine Gate | Used for |
|---|---|---|---|---|
| hero-deep | #232836 | #A19D98 | #10121E | hero falloff behind the headline |
| hero-lit | #E2D8C7 | #F4EEE3 | #C57B71 | light shafts, bounce light |
| hero-fg / hero-fg-2 | #E2D8C7 / #C9C1B4 | #232836 / #2A2F3B | #E2D3CE / #C9B4AE | hero headline / body |
| hero-veil | #232836 | #E2D8C7 | #10121E | near veil over the far plate |
| cta-bg / cta-fg | #E2D8C7 / #232836 | #232836 / #E2D8C7 | #E2D3CE / #10121E | the one primary button |
| paper-bg | #E2D8C7 | #E2D8C7 | #2D1827 | paper ground |
| paper-fg / -2 / -3 | #232836 / #3A404E / #525764 | same as Oxide | #E2D3CE / #CDB7B1 / #A98F8C | paper text ladder |
| paper-line | #A19D98 | #A19D98 | #5E3A4A | ruled table lines (decorative, 1.6:1 floor) |
| paper-accent | #7C2D32 | #3A404E | #D98F84 | links and accents on paper |
| deep-bg | #232836 | #3A404E | #10121E | deep ground |
| deep-fg / -2 / -3 | #E2D8C7 / #A19D98 / #8B8E97 | #E2D8C7 / #C3BDB3 / #A19D98 | #E2D3CE / #B8A5A3 / #8D7F86 | deep text ladder |
| deep-line | #3A404E | #5B606C | #2D1827 | rules on deep |
| deep-accent | #C57B71 | #E2D8C7 | #C57B71 | accents on deep |
| window-bg / side / col | #E2D8C7 / #D6CCBB / #D9D0C0 | #ECE5D8 / #DDD4C4 / #E2D8C7 | #181A28 / #14162299 / #21182A | the 3D product window |
| window-fg / -2 | #232836 / #4A505D | #232836 / #4A505D | #E2D3CE / #B8A5A3 | text in the product window |
| card-bg | #EEE7DB | #F4EEE3 | #2D1827 | rule cards and doc layer in the hero |
| signal / signal-fg | #7C2D32 / #E2D3CE | #232836 / #E2D8C7 | #7C2D32 / #E2D3CE | signal fills |
| signal-text-deep | #C57B71 | #E2D8C7 | #C57B71 | signal as text on deep |
| screen-bg / fg / fg-2 / hot | #1A1E29 / #E2D8C7 / #A19D98 / #C57B71 | #232836 / #E2D8C7 / #A19D98 / #E2D8C7 | #0B0C15 / #E2D3CE / #B8A5A3 / #E08C80 | terminals and telemetry readouts |
| screen-lines | 1 | 0 | 1 | scanlines on `.telemetry` on or off |
| tier4-bg / tier4-fg | #7C2D32 / #E2D3CE | #232836 / #E2D8C7 | #7C2D32 / #E2D3CE | Tier 4 chip |
| selection-bg / -fg | #7C2D32 / #E2D3CE | #3A404E / #E2D8C7 | #C57B71 / #10121E | `::selection` |
| focus-hero / -deep / -paper | #C57B71 / #C57B71 / #7C2D32 | #232836 / #E2D8C7 / #232836 | #C57B71 / #C57B71 / #D98F84 | 2 px focus ring, 3 px offset |

The page scrollbar uses `scrollbar-color: var(--deep-fg-3) var(--deep-bg)`, so it follows the direction too.

## Texture

There are no SVG `feTurbulence` filters anywhere. Texture is made in two ways:

1. **Far plate shader** (`site/src/components/HazeShader.tsx`). This is one GLSL 300 es fragment shader mounted with Paper's `ShaderMount`. It reads a five-stop ladder from the direction:
   - **Moon and Oxide:** the ladder is laid across a diagonal band of moonlight, plus film grain at `grain = 0.05` lightness (5%), re-seeded 24 times a second.
   - **Shrine:** the ladder rises as light from below the fold and is seen through an 18 px RGB triad with staggered scan gaps. Dark areas keep a faint lattice and bright areas light their phosphors.
   - **Reduced motion:** with `prefers-reduced-motion`, `speed` is 0 and the plate holds a still frame.
2. **Canvas tiles** (`site/src/lib/textures.ts`). At load, a 256 px grain tile and an 18 px triad tile are drawn to canvas and exposed as `--tex-grain` and `--tex-triad`. `.telemetry` surfaces (terminals, dot-matrix readouts) put the triad over themselves at 0.38 opacity, and only when `screen-lines` is 1. So in Oxide Haze the CRT texture lives only inside live telemetry, and every other surface stays clean.

## Type

| Role | Face | Setting |
|---|---|---|
| Display and UI | Gabarito Variable (`@fontsource-variable/gabarito`) | headings `text-wrap: balance`, tracking -0.02em to -0.035em |
| Code, ids, readouts | JetBrains Mono Variable (`@fontsource-variable/jetbrains-mono`) | rule ids, terminal, CLI docs |

- Fonts are self-hosted through Fontsource. The page makes no font CDN requests.
- Every number on the page uses `font-variant-numeric: tabular-nums` (the `.tnum` class, plus the default on tables, charts and NumberFlow).
- Body copy sits between 55 and 72 characters per line (`max-width: 62ch` for ledes, `72ch` for long reads). Section headings are capped at `22ch`.
- Scale:
  - section h2: `clamp(34px, 4.4vw, 62px)`
  - hero h1: `clamp(44px, 5.4cqi, 84px)`, a container query unit, as in Canopy
  - benchmark headline figure: `clamp(76px, 12vw, 184px)`
  - closing line: `clamp(44px, 7vw, 104px)`

## Motion

| Name | Curve | Used for |
|---|---|---|
| `--ease-spring` | `cubic-bezier(.16, 1.12, .3, 1)` | hero layer build, card lift, drawer |
| `--ease-inout` | `cubic-bezier(.65, 0, .25, 1)` | card moves between columns |
| `--ease-expo` | `cubic-bezier(.16, 1, .3, 1)` | small UI transitions, section reveals |

- **Hero build.** Four layers fly in from depth: the window, then cards at 0.25 s, the doc at 0.6 s, the cursors at 1 s.
- **Pointer tilt.** The pointer moves the stack by up to 3.5 degrees. Hovering the stack lifts the layers by +46, +120 and +120 px in Z.
- **Autoplay.** The board plays a script with two named cursors, `solver` and `ledger`. It pauses for 6 s after any user input and stops when the hero is off screen.
- **Direction switch.** The pill slides with a `motion` `layoutId` spring (stiffness 520, damping 38).
- **Numbers.** Figures count with `@number-flow/react`.
- **Reduced motion.** `prefers-reduced-motion: reduce` turns off autoplay, tilt, shader time, light shafts, dust and every reveal. Layouts and content stay the same.

## Components and libraries

| Need | Library | Where |
|---|---|---|
| Drawer, Tabs, RadioGroup, Select, ToggleGroup, Collapsible, Dialog | `@base-ui/react` 1.9 | RuleDrawer, InstallLine, Showcase, Paths, RuleMatrix, Docs, CommandPalette |
| Layout animation | `motion` | direction pill, route stages |
| Animated numbers | `@number-flow/react` | benchmark headline, rule count |
| Command palette | `cmdk` | ⌘K over 93 rules, 11 myths, CLI commands, install lines, sections, directions |
| Toasts | `sonner` (unstyled, themed) | copy confirmations |
| Functional icons | `@phosphor-icons/react` | search, copy, close, caret, check. No decorative icons. |
| Shader | `@paper-design/shaders-react` `ShaderMount` with a custom fragment shader | hero far plate |
| Charts | `recharts` | ETW footprint bars, latency scatter |

## Copy rules

These are enforced by review and by `design-guard/taste-guard.sh`:

- No eyebrows above headings, no 01/02 section numbers, no static badges, no decorative icons.
- No bento grids, nested cards, KPI card rows or coloured edge stripes. Numbers sit in ruled tables or one large figure.
- No em-dashes, no arrow glyphs, no "Learn more", no hype words. Rule titles in the catalog that contain em-dashes are cleaned for display by `clean()` in `site/src/lib/data.ts`.
- One primary CTA per viewport: "Install Stratum" in the hero. Everything else is a ghost or text button.
- Every number comes from a real run (`docs/benchmarks.md`, `docs/cohenpc-*.json`, the catalog export). Nothing is invented.

## Accessibility

- WCAG AA in all three directions. `npm run contrast` checks 78 text, UI and focus pairs (26 per direction), and all pass. Decorative hairlines are held to a 1.6:1 floor and are labelled decorative.
- Every control can be reached by keyboard. Drawer and dialog trap focus and close on Esc. The direction switcher is a radio group. Tier filters are toggle buttons with full-meaning labels ("Tier 4: Extreme. Breaks servicing or edits firmware").
- Hold-to-copy (Tier 4 plan, Deep-Strip build) also responds to a held Space or Enter, and a short press does nothing.
- The hero cards are real buttons. Each one says where it will move ("Move to Planned").

## Verify

```sh
cd site
npm install
npm run build        # tsc + vite build, exits 0
npm run contrast     # WCAG pairs for all three directions
/Users/cococool/src/design-guard/taste-guard.sh "$PWD"
```
