# Stratum

Make Windows 11 faster, and undo any of it exactly.

Stratum checks your PC, switches on the changes that fit it, and applies them in one click. It keeps the old value of everything it touches, so you can undo one change or all of them, in any order.

- **Tune.** 50 changes in six groups: Repair, Games, Privacy, Cleanup, Look and feel, and Security trade-offs. 21 are on by default. Each one says what it does, what it costs and who documents it.
- **Test.** Switches a change on and off 16 times in random order, measures each time, and keeps it only if it clearly helps on your PC.
- **Drivers.** Names the driver that holds up your processor and causes stutter or crackling sound.
- **Custom Windows.** Builds an installer from Microsoft's own ISO with your choices already in it.

It also lists 13 popular tweaks that do nothing or make things worse, and Repair undoes several of them.

## Install

In PowerShell on Windows 11:

```powershell
irm https://stratum-os.pages.dev/install.ps1 | iex
```

Open the app with `stratum-gui`, or use the terminal:

```
stratum                 show what it would change
stratum apply           make the recommended changes
stratum undo            put everything back
stratum test game-mode  find out if one change helps
stratum drivers         find the driver behind stutter
stratum image --iso Win11.iso --out Mine.iso
```

## The code

| Folder | What's in it |
|---|---|
| `crates/stratum-core` | Everything that reads or changes Windows. The rules are data, in `src/rules.json` and `src/myths.json`. |
| `crates/stratum-cli` | `stratum.exe` |
| `crates/stratum-gui` | `stratum-gui.exe` |
| `crates/stratum-theme` | Colors and fonts |
| `site` | The website, which reads the same rule files |

To add a change, add an entry to `rules.json`. The app, the terminal, the custom installer and the website all pick it up.

## Test

```sh
cargo test --workspace
```

On a Mac or Linux, the app and terminal run against an example PC, so you can work on them without Windows. This test applies and undoes every rule on the machine you run it on, so use a throwaway Windows:

```sh
cargo test -p stratum-core -- --ignored
```

License: Apache-2.0.
