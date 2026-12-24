# Stratum

Make Windows 11 faster, and undo any of it exactly.

Stratum checks your PC, switches on the changes that fit it, and applies them in one click. It keeps the old value of everything it touches, so you can undo one change or all of them, in any order.

- **84 changes** in seven groups: Repair, Games, Privacy, Cleanup, Look and feel, Experiments, and Security trade-offs. 25 are recommended, and only those that fit your PC are made. Each one says what it does, what it costs, which setting it touches and who documents it.
- **Test.** Switches a change on and off 16 times in random order while your game runs, and keeps it only if it clearly helps.
- **Stutter finder.** Names the driver that holds up your processor and causes stutter or crackling sound.
- **Graphics driver.** Installs only the driver from NVIDIA's or AMD's package, removes the add-ons, and can go back.
- **BIOS.** Reads and changes BIOS settings from Windows on desktop boards with an AMI BIOS. It needs AMI's SCEWIN, which comes with MSI Center. On other PCs it says where to find the setting and restarts into the menu.
- **Custom Windows.** Builds a USB installer from Microsoft's own ISO, or puts a second Windows on a virtual disk next to yours.
- **Game focus.** Keeps browsers, chat and launchers off the cores your game wants.

It also lists 13 popular tweaks that do nothing or make things worse, and repairs several of them.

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
stratum gpu             install only the graphics driver
stratum bios            read and change BIOS settings
stratum focus           keep background apps off your game's cores
stratum image --out Mine.iso
stratum second make     a second, custom Windows next to this one
```

## The code

| Folder | What's in it |
|---|---|
| `crates/stratum-core` | Everything that reads or changes Windows. The rules are data, in `src/rules.json` and `src/myths.json`. |
| `crates/stratum-cli` | `stratum.exe` |
| `crates/stratum-gui` | `stratum-gui.exe`: a window around the interface in `site/src/app` |
| `site` | The interface, and the website, which runs it on an example PC |

To add a change, add an entry to `rules.json`. The app, the terminal, the custom installer and the website all pick it up.

## Test

```sh
cd site && npm ci && npm run build:app && cd ..
cargo test --workspace
```

On a Mac or Linux, the app and terminal run against an example PC, so you can work on them without Windows. `npm run dev` in `site` opens the interface at `/app.html`. After changing rules, `UPDATE=1 cargo test -p stratum-gui` refreshes the example the website uses. This test applies and undoes every rule on the machine you run it on, so use a throwaway Windows:

```sh
cargo test -p stratum-core -- --ignored
```

License: Apache-2.0.
