# YTMVI — YouTube Music Premium for GTA VI (PC)

[![Latest release](https://img.shields.io/github/v/release/thakid21/ytmvi?label=release&color=ff0033)](https://github.com/thakid21/ytmvi/releases/latest)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-555)](LICENSE)

**A clean, native Rust (`.asi`) fork of [AuxVI](https://github.com/MenfaMAN/auxvi) dedicated exclusively to YouTube Music Premium on GTA VI PC (Vodka Continued + VISE 1.1.0+).**

Zero DX12 overlays (`enable_overlay = false`, `frame_gen_compat = safe` in `vise.ini`), full compatibility with DLSS / FSR Frame Generation, and direct integration into GTA VI's native car radio, on-foot headphones, and in-game phone app.

---

## Features

- **100% YouTube Music Premium focused** — All Spotify code, desktop capture, local-file decoder, and unused dependencies removed for a lean native `.asi` plugin.
- **Full library inside the native radio menu** — Browse **Home / Mixes**, **Liked Songs**, private and public **Playlists**, **Albums**, **Podcasts**, and **Search** with covers using an Xbox/PlayStation controller or keyboard.
- **Large playlists & Liked Songs (up to 6,000 tracks)** — Dual continuation token support (`continuationItemRenderer` + `VLLM` `nextContinuationData`), progressive live streaming (`100+ → 2000+`), interrupt/resume when playback starts, and a lightweight `<2 ms` TSV disk cache (`plugins\ytm_radio\cache\`) with zero FPS impact (only 7 visible rows rendered; 8 MB LRU cover cap).
- **Vehicle radio acoustics & automatic on-foot headphones** — Audio routes through GTA VI's native radio engine in vehicles and hands off cleanly to on-foot headphones when exiting a vehicle.
- **Live Settings tab in-game** — Adjust volume boost, vehicle-exit behavior, CPU/RAM idle policy, headphones on foot, Driving widget over the minimap, and the in-game Phone app live (`plugins\ytm_radio\ytm-settings.txt`).
- **Frame Generation safe** — Draws exclusively via native game textures/sprites with no external DX12 overlay or separate Python/UI window.

> **Unofficial, and at your own risk.** This mod is not made or approved by Google, YouTube, Rockstar Games, or Take-Two. Requires your own legitimate YouTube Music Premium account signed in once (no paywall bypasses). Read [DISCLAIMER.md](DISCLAIMER.md) before installing.

---

## Requirements

- **GTA VI** (Xbox Series build `1.0.2.1`) running on Windows via **Vodka Continued** (latest).
- **VISE loader** (runner bundle `1.1.0` or newer) beside `vodka-continued.exe`.
- **Microsoft Edge** or **Google Chrome** installed on Windows (used with an isolated profile under `plugins\ytm_radio\ytmusic\` for legitimate one-time YouTube Music Premium sign-in).

---

## Install

1. Close GTA VI / Vodka Continued.
2. Download `ytmvi-<version>.zip` from [Releases](https://github.com/thakid21/ytmvi/releases/latest) and extract it into the folder containing `vodka-continued.exe` so the plugin sits at:
   ```text
   plugins\ytm_radio.asi
   ```
3. Keep Frame Generation compatibility enabled in `vise.ini` under `[vise]`:
   ```ini
   enable_overlay = false
   frame_gen_compat = safe
   ```
4. Launch GTA VI, get into a vehicle, hold the radio wheel button (**D-pad Left**), select **YouTube Music**, press **Right Stick** (or **Home**) to open the radio panel → **Settings** → select **YouTube Music Premium** once to sign in, close the browser window, and play.
5. For large Liked Songs lists (e.g. 2,000 tracks), let the playlist stay open ~15–20 s without playing the **first time** so all pages cache to `plugins\ytm_radio\cache\`. Subsequent launches load instantly.

### Updating
Close the game and extract the new zip over `plugins\ytm_radio.asi`. Your `plugins\ytm_radio.ini`, live settings, YouTube Music session, and playlist cache are preserved.

### Uninstall
Delete `plugins\ytm_radio.asi`, `plugins\ytm_radio.ini`, and the `plugins\ytm_radio\` folder.

---

## Controls

| Action | Controller | Keyboard (default in `ytm_radio.ini`) |
| --- | --- | --- |
| Open / close radio panel | Hold **D-pad Left** → **Right Stick Click** | `Home` |
| Tune to YouTube Music | Radio wheel → **YouTube Music** | `End` |
| Play / Pause | Panel button / controls | `P` |
| Previous / Next track | Controls / panel | `PageUp` / `PageDown` |
| Seek −10 s / +10 s | Controls | `,` / `.` |
| Station volume − / + | Hold **B / Circle** + triggers | `[` / `]` |

---

## Build from source (Windows)

Requires **Rust** (`rustup` / `cargo`) and **Python 3** (for release packaging).

```powershell
# Run core YouTube Music unit tests
Set-Location plugin
cargo test --lib -- tube:: prefs:: config:: check:: library:: ytmusic:: sound:: desktop:: car:: modes:: queue:: search:: browse:: screen::tube_view:: screen::widget_view::

# Build release plugin + clean zip package with SHA-256 digests
Set-Location ..
python tools/release.py
```

The release package is written to `dist/ytmvi-<version>.zip` (`plugins/ytm_radio.asi`).

---

## License & Attribution

Licensed under **GNU Affero General Public License v3.0 only** ([LICENSE](LICENSE)).

- Forked from **[AuxVI](https://github.com/MenfaMAN/auxvi)** (0.10.3) by MenfaMAN (AGPL-3.0-only).
- Audio/radio hook foundation originally based on **[ViceRadio](https://git.gtahub.st/EmberReD/viceradio)** by EmberReD.
