# Design

The app and the website are one interface. The website runs the real app on an example PC.

## Rules

- Decide for the person. Home has one button, and everything it will do is listed under it.
- Show the work. While changes are made, name each one with its exact setting, old value and new value.
- Undo replaces confirmation boxes. A switch works at once, and flipping it back is the undo.
- Say what a change does and what it costs in plain words. Setting names stay inside the row until it is opened.
- Lists use thin lines. No cards, badges, section numbers or decorative icons.
- Never show a number that wasn't measured.

## The layers

The picture on Home has one layer of rock for each recommended change that fits the PC. A layer is rough until its setting is right, then it settles flat. If Windows changes a setting back, its layer folds again. Pointing at a change lights up its layer. It draws only while something moves, so an open window doesn't cost any frames. The code is in `site/src/Strata.tsx`.

## Themes

Oxide Haze for dark Windows, Moon Haze for light, and Shrine Gate for people who press the dot in the corner. Colors are in `site/src/directions.json`, and `npm run contrast` checks that they are readable.

## Type

Gabarito for everything people read. JetBrains Mono for commands, setting names and file names.
