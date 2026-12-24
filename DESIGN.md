# Design

The app and the website share three themes, two fonts and the same words.

## Rules

- One main action per screen. In the app it is Apply, and after that it is Undo.
- Undo replaces confirmation boxes.
- Say what a change does and what it costs in plain words. Setting names and registry paths stay behind "Show the setting".
- Lists use thin lines. No cards, badges, section numbers or decorative icons.
- Never show a number that wasn't measured. Pictures use the example PC and say so.

## Themes

Oxide Haze is the default. The red or light dot in the top corner switches themes, and F2 does too in the app.

| | Oxide Haze | Moon Haze | Shrine Gate |
|---|---|---|---|
| Mood | dark slate and bone | light fog | near black and plum |
| Texture | film grain | film grain | colored screen dots |
| Signal color | `#7C2D32` | none, dark ink instead | `#7C2D32` |

The website's colors are in `site/src/directions.json`, and the app's are in `crates/stratum-theme`. `npm run contrast` and `cargo test -p stratum-theme` check them for readable contrast.

## Type

Gabarito for everything people read. JetBrains Mono for commands, file names and measurements.

## App pictures on the website

`stratum-gui --capture <folder>` saves every screen in every theme. The website uses four of them per theme, in `site/src/shots`.
