<div align="center">
<br />
<img src="docs/brand/icon.png" width="96" alt="Rusty Cleaner" />

# Rusty Cleaner

**A calm, fast system cleaner for Windows: junk files, registry leftovers, startup apps and disk space in one small window.**

**[Website](https://rcleaner.ship.ai.id)** &nbsp;·&nbsp; **[Download](#download)** &nbsp;·&nbsp; **[Features](#features)** &nbsp;·&nbsp; **[Safety](#safety)** &nbsp;·&nbsp; **[Screenshots](#screenshots)** &nbsp;·&nbsp; **[Build](#building-from-source)**

[![CI](https://github.com/mastomii/rcleaner/actions/workflows/ci.yml/badge.svg)](https://github.com/mastomii/rcleaner/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mastomii/rcleaner?include_prereleases)](https://github.com/mastomii/rcleaner/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/overview-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/overview-light.png" />
  <img src="docs/screenshots/overview-light.png" width="900" alt="Rusty Cleaner's home screen: a quick sweep button, drive and memory use, space freed so far and recent activity" />
</picture>

</div>

<br />

Rusty Cleaner is one small Rust binary built on [egui](https://github.com/emilk/egui). There is
no installer bloat, no account, no telemetry and no background service: it starts instantly,
shows you what it found, and changes nothing until you say so.

## Download

Grab the latest build from the [Releases](https://github.com/mastomii/rcleaner/releases) page.

| File | What it is |
| --- | --- |
| `rusty-cleaner-<version>-setup.exe` | Installer for Windows 10 and 11 (x64). Installs for your account only, no admin prompt needed. |
| `rusty-cleaner-<version>-windows-x64-portable.zip` | Portable build. Unzip anywhere and run `Rusty Cleaner.exe`. Settings and history stay in the `data` folder beside it. |
| `SHA256SUMS.txt` | Checksums of both files. |

Every push to `main` is also built and tested by [CI](https://github.com/mastomii/rcleaner/actions/workflows/ci.yml),
which keeps the plain `rusty-cleaner.exe` as a workflow artifact.

> The builds are not code-signed yet, so Windows SmartScreen may warn on first launch. Choose
> **More info → Run anyway**, or build it yourself from source.

## Features

- **Quick sweep** - one button looks for junk files and registry leftovers at the same time and
  tells you how much space you can get back.
- **Sweep** - pick exactly what to clean: Windows temp files, the Recycle Bin, error reports,
  memory dumps, shader and driver caches, update downloads, thumbnail cache, and the caches,
  cookies and history of Chrome, Edge, Brave, Vivaldi, Opera and Firefox. Apps such as Discord,
  Spotify, Teams, Slack, Zoom, Steam, Office and WhatsApp, and developer caches (VS Code, npm,
  Yarn, pip, NuGet, Cargo, Gradle) are covered too. Areas for apps you don't have are hidden.
- **Leftovers** - finds registry entries that point at programs and files that no longer exist
  (missing app paths, obsolete uninstall entries, dead startup entries, stale caches and
  installer folders) and removes the ones you choose, after saving a `.reg` backup.
- **Autostart** - everything that starts on its own, in three tabs: apps at sign-in (Run and
  RunOnce keys, Startup folders), scheduled tasks with what triggers them, and background
  services with how they start. Turn entries off without deleting them and spot ones whose
  program is gone. Windows' own tasks and services are hidden until you ask for them.
- **Apps** - every installed program with its icon, size and install date. Uninstall runs the
  app's own uninstaller, then looks for folders, shortcuts and registry keys it left behind.
- **Space map** - scan a drive or folder to see which file types and folders take the most room,
  drill into the biggest folders and send large files to the Recycle Bin.
- **Copies** - find identical files (compared by size, then by content hash) in the folders you
  pick, keep the newest and recycle the rest. Virtual machine disks and files that hold only
  empty space are never offered, and numbered parts are never selected for you.
- **Log** - everything Rusty Cleaner has done on this PC, with how much space it freed.
- **Easy on the eyes** - light, dark or system theme with a smooth crossfade, quiet animations
  while scanning and sweeping, and keyboard shortcuts (`Ctrl+1` … `Ctrl+9`) for every page.

## Safety

Cleaning tools should never surprise you. Rusty Cleaner is built around a few hard rules:

- **Preview first.** Nothing is removed until you have seen the list and pressed the button, and
  sweeping asks for a final confirmation (you can turn that off in Settings).
- **Your files go to the Recycle Bin.** Files from Space map and Copies are recycled, never
  deleted outright, and Copies always keeps at least one copy of every file.
- **Look-alikes are not copies.** Virtual machine disks and preallocated files can match byte
  for byte while each is a required piece of something larger, so Copies leaves them out.
- **Registry backups.** Before any registry entry is removed it is exported to a `.reg` file you
  can double-click to undo. If the backup fails, nothing is changed.
- **No surprises from links.** Symbolic links and junctions are never followed, and folder rules
  refuse to touch drive roots or other top-level folders.
- **Running apps are respected.** Browsers and apps that are still open are flagged before a
  sweep, and files that are in use are skipped.
- **Recent temp files are kept.** By default only Windows temp files older than 24 hours are
  removed, so running installers are not disturbed.
- **Standard user by default.** Rusty Cleaner runs without admin rights; areas that need them are
  marked and skipped. Use **Settings → Restart as administrator** when you want them too.

## Screenshots

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/cleaner-light.png" alt="The Sweep page with areas grouped by Windows, File Explorer and browsers" />
      <p align="center"><sub><b>Sweep</b> - choose areas, then preview</sub></p>
    </td>
    <td width="50%">
      <img src="docs/screenshots/sweep-results-dark.png" alt="Preview results in the dark theme: 179 MB found across seven areas" />
      <p align="center"><sub><b>Preview</b> - see what will go before anything is removed</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/done-light.png" alt="A finished sweep: 39 MB freed, 4,000 files removed" />
      <p align="center"><sub><b>Done</b> - what was freed and what was skipped</sub></p>
    </td>
    <td width="50%">
      <img src="docs/screenshots/apps-light.png" alt="The Apps page listing installed programs with icons, sizes and uninstall buttons" />
      <p align="center"><sub><b>Apps</b> - uninstall and clean up what is left</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/overview-dark.png" alt="The home screen in the dark theme" />
      <p align="center"><sub><b>Dark theme</b></sub></p>
    </td>
    <td width="50%">
      <img src="docs/screenshots/cleaner-dark.png" alt="The Sweep page in the dark theme" />
      <p align="center"><sub><b>Sweep</b> in the dark theme</sub></p>
    </td>
  </tr>
</table>

## Building from source

You need [Rust](https://rustup.rs) (stable) on Windows 10 or 11.

```powershell
git clone https://github.com/mastomii/rcleaner.git
cd rcleaner
cargo run --release        # build and start
cargo test                 # unit tests
```

### Packaging

`packaging\package.ps1` builds the release binary and writes the installer, the portable zip and
`SHA256SUMS.txt` into `dist\`. The installer needs [Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`winget install --id JRSoftware.InnoSetup -e`).

```powershell
powershell -ExecutionPolicy Bypass -File packaging\package.ps1
```

Add `-NoInstaller` to build only the portable zip, or `-SkipBuild` to package the last build.

### Releasing

Bump `version` in `Cargo.toml`, write the notes in `docs/releases/<version>.md`, commit, then
push a matching tag:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

The [Release workflow](.github/workflows/release.yml) runs the tests, builds both downloads on
Windows and publishes them as a GitHub release, with the notes from `docs/releases/`.

### Screenshot mode

For docs and visual checks the app can draw itself without taking focus, save a PNG and exit:

```powershell
target\release\rusty-cleaner.exe --screenshot shot.png --page cleaner --action analyze --light --frames 300
```

Pages: `overview`, `cleaner`, `registry`, `startup`, `programs`, `disk`, `dupes`, `history`,
`settings`. Actions: `analyze`, `smart`, `registry`, `disk`, `dupes`, `demo-clean` (fills a
throwaway folder in `%TEMP%` and sweeps only that).

## Where data is stored

| Location | Used when |
| --- | --- |
| `data` next to `Rusty Cleaner.exe` | That folder exists, as in the portable zip |
| `%APPDATA%\Rusty Cleaner` | Otherwise |

It holds `settings.json`, the activity log and the `Registry backups` folder. Nothing is sent
anywhere.

## Project layout

```
src/
  main.rs          start-up, command line, window
  app.rs           app state, background jobs, layout
  pages/           one file per page
  rules.rs         what each sweep area covers
  engine.rs        scanning and removing files
  registry.rs      leftover detection, .reg backup and fix
  startup.rs       autostart entries
  programs.rs      installed programs and uninstall
  deepclean.rs     traces left after an uninstall
  diskmap.rs       space map
  dupes.rs         duplicate finder
  sys.rs           Windows APIs
  theme.rs, widgets.rs, motion.rs, fx.rs, icons.rs   look and feel
packaging/         installer script and packaging
```

## License

[MIT](LICENSE) © 2026 mastomii. Bundled fonts (Inter, JetBrains Mono) are under the SIL Open
Font License; see [assets/fonts/LICENSES.txt](assets/fonts/LICENSES.txt).
