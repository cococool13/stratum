# Direction: Stratum on a Canopy frame

The token tables, type, motion and component contract are in [DESIGN.md](../../DESIGN.md). This file covers why the site looks the way it does: the three directions, and how Construct's Canopy hero was carried over.

## The idea

Stratum works in layers, from the hardware fingerprint up through probe, diagnosis, plan, apply and verify. Canopy's hero is a product drawn as a stack of 3D layers that come apart under the pointer, so it fits Stratum's way of working. We kept Canopy's frame and replaced its forest with the atmosphere from the two palette cards Stratum is named against. Moon haze is the far light, and the shrine gate is the phosphor and the danger signal.

## Three directions

**Oxide Haze (default).** A slate hero (#232836) lit by a band of moonlight across the bone and slate ladder, under 5% film grain. Paper sections are bone (#E2D8C7) with slate ink. The shrine's oxide (#7C2D32, #C57B71 and #E2D3CE) shows up only where something is dangerous or chosen: Tier 4, selection, focus, the hot line in a probe. The CRT texture is kept inside live telemetry, meaning the terminals and dot-matrix readouts, with 18 px scanlines and a triad at 0.38. Everything else stays clean. This is the house look: calm until something needs your attention.

**Moon Haze.** Light from top to bottom. The hero ladder is limited to its middle range (0.30 to 0.66), so the plate reads as fog with the light in it. There is no signal hue, and emphasis comes from ink weight. Tier 4 is a solid ink chip, not a red one. This is the editorial option, for docs and print.

**Shrine Gate.** Obsidian (#10121E) and plum (#2D1827). The ladder climbs from below as light through the gate, oxide to #C57B71 to ink, and is seen through an 18 px RGB phosphor triad with staggered scan gaps. The triad is computed per pixel in the shader, not overlaid as an image. This is the loud option, for launch moments.

All three pass WCAG AA on every text, UI and focus pair (`npm run contrast`, 78 of 78). Moon Haze was the hardest: the hero body needed #2A2F3B on #A19D98 (4.97:1). The focus ring had to split into hero, deep and paper variants, because no single colour clears 3:1 on both the bone and slate grounds.

## What construct-design returned for Canopy

We used `get_design("canopy")` plus its rebuild prompt. The source and prompt are saved locally and are not committed. `design_taste` filed it under:

- **world-as-metaphor**: the product sits inside a real place.
- **product-is-hero**: the UI is drawn at real fidelity and works on its own.
- **dark-one-light**: a dark ground with one light source.
- **owned-palette**: one field colour prints the whole world.

The structure it specifies:

- **Ground.** Three planes and one light:
  - a far photographic plate blended by luminosity, with deep falloff from the top, the bottom and behind the headline
  - five light shafts from beyond the upper right
  - dust motes on a canvas that only shine inside a shaft
  - a near plane of leaves at the lens, plus a faint shaft in front of the product
- **Stack.** A 1180×700 plane in `perspective: 2400px`, `rotateX(44deg) rotateZ(-19deg)`, scale .9 / .8 / .68 / .54 / .42 by container width, with `preserve-3d` all the way down.
- **Layers.** Window at z 0, cards at z 18, doc at z 96, cursors at z 150. On hover the layers lift by +46 / +120 / +120 (lerp .06).
- **Motion.** Assembly from depth on `cubic-bezier(.16,1.12,.3,1)`, with stagger delays of .25 / .6 / 1 s. Moves use `.95s` in-out. Autoplay runs after 6 s idle and pauses off screen. Interaction works both ways, card to doc and doc to card, with a 60 ms sine pop.
- **Type.** Gabarito. Headline `clamp(44px, 5.4cqi, 84px)`, line-height .95, tracking -0.04em.
- **Responsive.** Container breakpoints at 1080 and 560. The phone view pulls the stack left so the last column and the doc stay in view.

## How faithfully it maps

**Kept 1:1:**

- **Stack.** Perspective, rotation, the scale steps and all four Z depths, the lift values and the lerp.
- **Motion.** Both easing curves, the assembly order and delays, the 6 s idle autoplay that pauses off screen.
- **Interaction.** Two-way card and doc sync, and the sine pop: 520 to 880 Hz up, 760 to 460 Hz down, 60 ms.
- **Ground.** Five shafts, the dust that lights only inside the light, the far-plate falloff and the near veil.
- **Layout.** Gabarito, the cqi headline, the 1080 / 560 container breakpoints, the header band with copy and the CTA on the right.
- **Reduced motion.** It follows the same rules.

**Changed on purpose:**

| Canopy | Stratum | Why |
|---|---|---|
| Forest photograph as the far plate | Custom GLSL ladder shader (grain or triad) through Paper `ShaderMount` | The palettes are atmospheres, not places. One shader prints all three directions. |
| Leaves at the lens, dappled shade on the sheets | Dropped | No foliage in this world. The near veil and grain carry the depth instead. |
| Board: Backlog, This week, In review, Shipped | Diagnosed, Planned, Applied, Verified | Stratum's real pipeline. The seven cards are real rule ids from the catalog. |
| Spec doc "Pricing page, v3" | The `DIAG_DPC_STORM` diagnosis: a dot-matrix readout of 11,202 DPC/s in Wdf01000.sys, plus a checklist of the three linked rules | Real figures from the ETW probe on the reference machine. |
| Cursors Maya and Tomás | `solver` and `ledger` | The two parts of Stratum that move work: the planner and the rollback ledger. |
| Tag chips tinted per team | Tier chips | Risk tier is the only category a card needs. |
| "Start free" pill | "Install Stratum", with a copyable `cargo install` line | The one primary CTA. |

## Below the hero

Canopy is only a hero. The sections below follow the library's advice for scrolling sites: each section is a different kind of thing, on alternating paper and deep grounds, ending on a scene.

| Section | What it is | Ground |
|---|---|---|
| **Paths** | New (PGOS) versus OG (deep-strip), as a rule-picker radio with routed stages | |
| **Benchmarks** | One NumberFlow headline figure, three tabs (footprint, ETW, latency), recharts, ruled tables. All from `docs/benchmarks.md`. | |
| **Preview** | CLI terminal (`plan`, `bench`, `probe`) and GUI mock. Labels are the GUI's own strings. | |
| **Rules** | All 93, with search, tier toggles, a category select and an empty state. Each opens a Base UI Drawer with the exact Windows mutation. | deep |
| **Myths** | The 11 debunked claims with verdicts | |
| **Docs** | CLI reference, ISO and VHDX builds, the SCEWIN audit and patch flow, Tier 4 disclosures. Tier 4 plans copy only on a hold. | |
| **Closing** | A scene that returns to the hero plate | |

## Known gaps, stated plainly

- **winget.** `winget install Stratum.CLI` appears in the full install tabs because the brief asked for it. No such package exists yet. Only the `cargo` line is shown in the hero.
- **`stratum watch` and `stratum theme`.** These are being added to `crates/stratum-cli` in parallel with this site and are not committed yet. Until they land, the CLI showcase uses `plan`, `bench` and `probe`, which already ship. The crate's `ThemeId` (OxideHaze, MoonHaze, ShrineGate) uses the same three directions, so the site, the TUI and the GUI can share one skin once `watch` lands.
- **GUI proposals.** The GUI's dot-matrix home readout is a proposal for `stratum-gui`, not something it ships today. A footnote on the page says so.
- **Terminal output.** It is shortened and restyled for the page. Every figure in it comes from the reference run.
