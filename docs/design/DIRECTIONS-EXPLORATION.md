# Stratum directions exploration

Three visual directions for Stratum, each implemented as a real theme and shown on every surface: web, guided CLI, the `stratum watch` TUI and the native shell.

Open [`directions-board.html`](directions-board.html) in a browser. It is one self-contained file with no network requests. The switch in its header reskins the whole page, and `Ctrl+K` (`⌘K` on a Mac) opens the command palette.

## The idea

One light, three atmospheres. A direction is fourteen colour tokens, a grain strength and a phosphor pitch. Everything else (layout, type, components, copy) is shared. Colour is reserved for state: the oxide accent marks the one selected thing, the four risk words carry the four tier colours, and red appears on an instrument only when a finding is active.

The tokens live in `crates/stratum-theme`. The CLI, the TUI and the GUI read the same `stratum-theme.toml` from the user config directory, so a theme set in one is the theme in all three.

| Where | How to switch |
| --- | --- |
| Any command | `--theme oxide-haze`, `--theme moon-haze`, `--theme shrine-gate` (not saved) |
| CLI | `stratum theme set <id>` saves it, `stratum theme show` prints the tokens |
| `stratum watch` | `t` previews the next theme, `:theme <id>` picks one |
| Native shell | `F2`, the switch in the top bar, or the palette. Saved, and a running shell follows the file within a second |

## The three directions

### Oxide Haze, the recommended default

Moon haze slate under 5% film grain, with the Shrine gate oxide as the only accent. CRT scanlines appear only inside telemetry cells, at an 18 px triad pitch, so the instrument reads as an instrument and the rest of the app stays quiet.

| Token | Hex | Token | Hex |
| --- | --- | --- | --- |
| background | `#232836` | accent | `#7C2D32` |
| surface | `#292E3C` | accent_hot | `#C57B71` |
| elevated | `#3A404E` | on_accent | `#E2D3CE` |
| hairline | `#4E5461` | safe | `#9DB8A0` |
| ink_primary | `#E2D8C7` | caution | `#D9B36C` |
| ink_secondary | `#A19D98` | warning | `#DE9865` |
| ink_muted | `#747883` | danger | `#EB8A82` |

Why it leads: it is dark without being a gamer skin, the accent is owned (oxide, not neon), and it keeps the CRT texture where it means something.

Risk: `ink_muted` on `surface` is 3.07:1, so muted ink is limited to large labels and never carries body text.

### Moon Haze, the daylight option

The same ladder turned over: bone ground, slate ink, grain and no scanlines at all. There is no glow anywhere. It is built to sit next to a spreadsheet at noon.

| Token | Hex | Token | Hex |
| --- | --- | --- | --- |
| background | `#E2D8C7` | accent | `#3A404E` |
| surface | `#EBE4D8` | accent_hot | `#232836` |
| elevated | `#F2EDE6` | on_accent | `#E2D8C7` |
| hairline | `#A19D98` | safe | `#2E5A44` |
| ink_primary | `#232836` | caution | `#6E5210` |
| ink_secondary | `#3A404E` | warning | `#8A4718` |
| ink_muted | `#747883` | danger | `#8E2A2E` |

Why it exists: a tool that changes boot settings should be readable in a bright room. The accent here is slate, so the only chroma on screen is the risk words and an active finding.

Risk: the scrub bars lose their heat ramp on a light ground. The selected sample is marked by its knob more than by colour.

### Shrine Gate, the opt-in console

Obsidian to oxide, with an 18 px RGB phosphor triad over the whole canvas. This is the Construct `dark-one-light` rule taken literally: the room is dark, and the only light is data.

| Token | Hex | Token | Hex |
| --- | --- | --- | --- |
| background | `#10121E` | accent | `#7C2D32` |
| surface | `#1D1522` | accent_hot | `#C57B71` |
| elevated | `#2D1827` | on_accent | `#E2D3CE` |
| hairline | `#51212C` | safe | `#8FB59A` |
| ink_primary | `#E2D3CE` | caution | `#D8B26A` |
| ink_secondary | `#D4A7A0` | warning | `#E08A5A` |
| ink_muted | `#975D5B` | danger | `#F0655A` |

Why it is opt-in: full-canvas scanlines are a strong flavour. They are right for a session spent watching latency and wrong for a first run.

Risk: the triad sits over body text. It is drawn at low alpha and every pair still clears its floor, but long reading is more comfortable in the other two.

## Contrast

Every theme promises 19 ink and ground pairs, and `cargo test -p stratum-theme` asserts each one. The board recomputes 18 of them live in the browser (the nineteenth is the primary button, background-coloured text on an ink fill, which is the same two colours as primary ink on background).

| Floor | Applies to |
| --- | --- |
| 4.5:1 | primary and secondary ink, the four status colours, text on the accent |
| 3:1 | muted ink and the hot accent, both limited to large labels and marks |

Tightest pairs: Oxide Haze muted on surface 3.07:1, Moon Haze muted on background 3.13:1, Shrine Gate muted on surface 3.41:1.

Two rules keep the unpromised pairs off the screen. Muted ink is never drawn on the elevated layer, and rows on the elevated layer use primary ink only.

## What each surface shows

**Web.** One claim, one measured figure, one action. The figure is the 5x7 dot readout of `11,202 DPC/s`.

**Guided CLI.** `stratum plan`, `apply --dry-run`, `bench`, `myths` and `theme show`, with a single-line progress bar and a sign-off line. The pipe toggle shows that the same command prints pure JSON when it is not on a terminal.

**`stratum watch`.** Four panes: topology and CPU Sets, DPC/ISR and latency, the catalog of 93 rules, and the ledger with its stream. Keys `1` to `4`, `j`, `k`, `Enter`, `:`, `t` and `f` work in the prototype as they do in the TUI.

**Native shell.** A calm Home with one primary action (`Compile & Preview Plan`), a Telemetry drill-down, the manual Matrix and the Ledger. Tier 4 needs the typed `CONFIRM-TIER4` and then a 1.2 second hold. Releasing early drains the hold.

Figures on the board are the COHENPC reference capture: `Wdf01000.sys` at 11,202 DPC/s and 267.26 ms over 10 s, a 500.0 µs kernel timer, 0.15 µs scheduler wakeup p50 and 31.67 ns/hop DRAM latency. The per-sample wakeup streams on the board are simulated around those values and are labelled as such. The native shell samples the real machine.

## Construct references

Pulled from Construct Design and rebuilt in Rust for the shell and in plain HTML for the board.

| Reference | Where it is used |
| --- | --- |
| `dot-readout` | The 5x7 readout on the web hero and the Telemetry instrument |
| `scrub-bars` | Scheduler wakeup samples and the ledger timeline |
| `rule-picker` | New PGOS against OG Classic on Home |
| `hold-to-confirm` | The Tier 4 unlock, LIVE arming and the UEFI patch plan |
| `dark-one-light`, `light-as-data` | The colour rule for all three directions |
| `hover`, `manners` | Hover and focus behaviour, and no unprompted motion |
| `dot-balance`, `donut-chart`, `furnace` | Studied for reference |

## Deliberate limits

- The board uses system font stacks (one sans, one mono) so it stays a single file. The site self-hosts its fonts.
- Nothing on the board animates until you act on it. The watch prototype streams samples only while it has focus, and all motion is off under Reduce Motion.
- The board is a snapshot. Its tokens, rules and plan were exported from the workspace on 2026-12-10. If the tokens in `stratum-theme` change, the board needs a rebuild.
- The native shell uses the two fonts egui ships with. A heavier display weight would need a bundled font.

## Recommendation

Ship Oxide Haze as the default, Moon Haze as the daylight option and Shrine Gate as the opt-in console. All three are already selectable, so this is a choice of default and not a build decision.
