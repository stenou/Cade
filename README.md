# Cade

An arcade emulator frontend written in Rust ([egui](https://github.com/emilk/egui)). It lists the games in your ROM folders, shows snapshots and MAME metadata, and launches the emulator. You can drive it from the couch with a keyboard or a gamepad.

## Features

- Any number of emulators, each with its own ROM folders, file extensions and command line
- MAME metadata (real titles, year, manufacturer, parent/clone) read from `mame -listxml`, cached per MAME version
- BIOS, device and mechanical sets are hidden automatically, and so are games MAME marks as not working. Clones can be hidden too
- Optional [catver.ini](https://www.progettosnaps.net/catver/) support adds genres, excludes categories (casino, mahjong, slot machines…) and can hide mature titles
- Snapshots from `snap/<rom>.png`, `snap/<rom>.jpg` or MAME's `snap/<rom>/0000.png`, falling back to the parent's snapshot for clones
- Favorites, play count, time played and last played, saved between runs
- Filters (All, Favorites, Recently played) and live search
- Keyboard and gamepad controls you can remap, including Ctrl/Alt/Shift on their own for arcade encoders
- Built for cabinets: a menu with Restart / Shut down / Exit to desktop, a mouse cursor that hides when idle, and a gamepad combo that force-quits a stuck game
- Minimizes while a game runs, and reliably takes the foreground back when the emulator exits

## Getting started

1. Install [MAME](https://www.mamedev.org/release.html) (`winget install MAMEdev.MAME`, or `sudo apt install mame`) and put your ROMs in its `roms` folder.
2. Download Cade from the [latest release](https://github.com/stenou/Cade/releases/latest) and unzip it anywhere:
   - **Windows:** run `cade.exe`. It's a single file with nothing else to install. Windows may warn that it's from an unknown publisher; choose **More info → Run anyway**.
   - **Linux:** `tar xzf cade-*.tar.gz`, then run `cade` from the extracted folder.
3. If Cade doesn't find any games, it opens **Set up Cade**. It looks for MAME in the usual places. Use **Browse…** to pick the emulator program and ROM folder if it guessed wrong, then click **Save and scan**. It can also install the Start + Coin exit combo into MAME for you.

You can reopen setup any time from the menu (**Esc → Set up emulator…**). Everything is stored in a commented config file: `%APPDATA%\cade\config.toml` on Windows, `~/.config/cade/config.toml` on Linux. Controls, filters, cabinet options and extra emulators are set there. Choose **Rescan games** in the menu (or press **R**) after editing it.

### Building from source

```sh
cargo run --release
# or with a specific config file
cargo run --release -- --config path/to/config.toml
``` Favorites and stats are kept in `state.json` in the same data folder.

```toml
[[emulator]]
name = "MAME"
executable = "C:/mame/mame.exe"
working_dir = "C:/mame"
args = ["{name}", "-rompath", "{rom_dir}"]   # {path} {name} {file} {rom_dir}
rom_dirs = ["C:/mame/roms"]
extensions = ["zip", "7z"]
snap_dirs = ["C:/mame/snap"]
metadata = "mame"                            # or "none"
```

## Controls

The defaults below work with a keyboard, an Xbox-style pad, and I-PAC style arcade encoders, which send `1` for Start, `5` for Coin and LCtrl / LAlt / Space for buttons 1–3. Remap any action in the `[keys]` and `[gamepad]` sections of the config.

| Action (config name)      | Keyboard                    | Gamepad           |
|---------------------------|-----------------------------|-------------------|
| Move (`up`, `down`)       | Up / Down                   | D-pad, left stick |
| Page (`page_up`, `page_down`) | Left / Right, PgUp / PgDn | D-pad left / right |
| First / last (`home`, `end`) | Home / End               |                   |
| Play (`launch`)           | Enter, 1, Ctrl, double-click | A, Start         |
| Back / menu (`back`)      | Esc, Backspace, Alt         | B                 |
| Menu (`menu`)             | M                           | Guide             |
| Favorite (`favorite`)     | F, Space                    | Y                 |
| Next / prev filter (`next_filter`, `prev_filter`) | Tab, 2 | RB, Select / LB |
| Search (`search`)         | /                           |                   |
| Hide clones (`toggle_clones`) | C                       | X                 |
| Rescan (`rescan`)         | R                           |                   |
| Fullscreen (`fullscreen`) | F11                         |                   |

**Back** clears the search if there is one, otherwise it opens the menu: Back to games, Rescan, Toggle fullscreen, Exit to desktop (`allow_exit`), Restart and Shut down (`power_menu`).

While a game runs, holding the gamepad `kill_combo` (default Start + Select) for `kill_hold_secs` force-quits the emulator.

## Setting up a cabinet

1. **Exit games without a keyboard.** Tick the exit-combo box in **Set up Cade**, or do it by hand: copy [`extras/mame/ctrlr/cade.cfg`](extras/mame/ctrlr/cade.cfg) to `<mame>/ctrlr/` and set `ctrlr cade` in `mame.ini`. Then Start + Coin (keys `1` + `5`) or Start + Select on a gamepad quits back to Cade. Setting `skip_gameinfo 1` in `mame.ini` also skips MAME's info screen.
2. **Trim the list.** Download `catver.ini`, set `catver = "..."` on the emulator, and adjust `exclude_categories` / `hide_mature`.
3. **Lock it down.** Set `fullscreen = true`, and set `allow_exit = false` so players can't drop to the desktop.
4. **Boot straight into Cade (Windows).** Turn on automatic sign-in (`netplwiz`, or Settings → Accounts → Sign-in options). Put a shortcut to `cade.exe` in `shell:startup`, or for a true kiosk, make Cade the shell with [Shell Launcher](https://learn.microsoft.com/windows/configuration/shell-launcher/). Pause Windows Update and turn on Do Not Disturb so pop-ups don't cover games.

## Building on Windows without Visual Studio

The GNU toolchain works, but it needs `dlltool` from MinGW-w64:

```sh
rustup default stable-x86_64-pc-windows-gnu
winget install BrechtSanders.WinLibs.POSIX.UCRT   # then make sure its mingw64\bin is on PATH
```

## Releasing

Releases are manual: go to **Actions → Release → Run workflow** on `main`. The version comes from the [Conventional Commits](https://www.conventionalcommits.org/) since the last `vX.Y.Z` tag:

| Commit message            | Version bump |
|---------------------------|--------------|
| `fix: ...`, `perf: ...`   | patch        |
| `feat: ...`               | minor        |
| `feat!: ...` or a `BREAKING CHANGE:` footer | major (minor while on 0.x) |
| `chore:`, `docs:`, `ci:`, ... | none (nothing to release) |

The workflow builds Windows and Linux binaries, then creates the tag and GitHub release with the binaries and generated release notes attached. It publishes nothing unless every build succeeds. The first release uses the version in `Cargo.toml` (0.1.0). After that, the version comes from tags and is stamped into the build, so `Cargo.toml` in the repo is not bumped.

Run options:
- **bump**: `auto` decides from the commits. `patch` / `minor` / `major` forces that bump, taken literally, so `major` on 0.x gives 1.0.0.
- **dry run**: shows the version and release notes in the run summary without building or publishing anything.

The logic lives in [`.github/scripts/next-version.sh`](.github/scripts/next-version.sh), which you can run locally from the repo root to preview the next version.

## Layout

| File | Purpose |
|------|---------|
| `src/config.rs`   | TOML config, default template, path resolution |
| `src/library.rs`  | Background ROM scan, snapshot lookup, metadata and catver merge, list filters |
| `src/mame.rs`     | Streaming `-listxml` parser and cache |
| `src/launcher.rs` | Argument placeholders, process spawn / exit / force-quit, restart and shutdown |
| `src/input.rs`    | Actions, configurable keyboard and gamepad bindings (gilrs), kill combo |
| `src/state.rs`    | Favorites and play stats |
| `src/platform.rs` | Taking the foreground back on Windows |
| `src/setup.rs`    | First-run setup screen: emulator detection, config writing, exit-combo install |
| `.cargo/config.toml` | Static C runtime for Windows release builds (no VC++ redistributable needed) |
| `src/app.rs`      | The UI and menu |
| `extras/mame/`    | MAME controller config with exit combos |
