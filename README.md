# Elgato Control Center (mini)

A small Windows tray app for Elgato Key Lights. Left-click the tray icon to open a
popover where you can switch each light on or off and adjust brightness and colour
temperature. Built with Rust and [Rune](https://github.com/anomalyco/rune), a native
GPU-rendered UI framework, so it ships as a single `.exe` with no WebView or other runtime.

Not affiliated with or endorsed by Elgato or Corsair; "Elgato" and "Key Light" are their
trademarks and are used here only to say which lights this works with.

## Features

- Finds lights automatically via mDNS (`_elg._tcp`) on every network interface.
- Add a light by IP if discovery is blocked (`192.168.1.50` or `192.168.1.50:9123`).
- Per-light power switch, brightness (3–100 %) and temperature (2900–7000 K).
- Tray icon reflects state: filled disc when any light is on, ring when all are off,
  dimmed when no light is reachable. It follows the taskbar's light/dark theme.
- Tray menu: Open, All lights on/off, Rescan network, Start with Windows, Show in Start menu, Quit.
- Settings (the gear in the popover's header): Start with Windows and Show in Start menu,
  in place of the lights until you close them.
- Launching the app again while it runs opens the popover.
- Remembers known lights between launches (`%APPDATA%\local.elgato-control-center\lights.json`),
  keyed by serial number, so a light that DHCP moves to a new IP is followed rather than duplicated.
- Keyboard friendly: Tab through every control, arrow keys on sliders, Esc to close.
  Screen readers get labelled buttons, a switch and sliders with their values.

## Build

Requirements: Rust and the MSVC build tools. `rust-toolchain.toml` pins the toolchain Rune
needs (rustup installs it on first build).

```
cargo build --release
```

The executable is `target\release\elgato-control-center.exe` (about 17 MB). It is a
windowed program, so no console appears in either debug or release builds.

## Installing

There is no installer: put the `.exe` wherever you want to keep it and run it. The first
launch opens the popover with a short setup: start with Windows, and add a Start menu
shortcut. Finishing it also lists the app in Settings > Apps, from where it uninstalls like
any other app (`elgato-control-center.exe --uninstall`): that removes the shortcut, the
startup entry and the saved lights, and leaves only the `.exe` for you to delete.

If the `.exe` is moved, the next launch from its new place takes over the shortcut, startup
entry and Settings entry. A second copy that still exists elsewhere (a dev build, say) leaves
them alone.

Rune is pre-release and pinned to one `dev` revision in `Cargo.toml`. To update it, change
every `rev` there together, then rebuild and run the tests.

## Tests

```
cargo test
```

The popover tests drive the real view headlessly (clicks, typing, hover). Two opt-in tests
touch real things and are skipped by default: one talks to a light, the other toggles the
"Start with Windows" registry entry and restores it.

```
set ELGATO_TEST_LIGHT=192.168.1.50
cargo test -- --ignored
```

To look at the popover without a light, render it headlessly with sample data:

```
cargo run --features devtools -- --window popover --snap popover.png --scene demo --scale 2
```

Scenes: `demo`, `empty`, `scanning`, `adding`, `settings`, `welcome`.

## Layout

```
src/main.rs       tray icon and menu, window setup, single instance
src/ui.rs         popover state: placement beside the tray icon, coalesced writes, scenes
src/ui/view.rs    popover view
src/backend.rs    known lights, persistence, scan/refresh/add/remove/set
src/store.rs      known-light map: keying by serial, merging network results
src/lights.rs     mDNS discovery and the Key Light HTTP API
src/tray_look.rs  tray icon drawing and tooltip
src/autostart.rs  "Start with Windows" (HKCU Run key)
src/install.rs    first-run setup, Start menu shortcut, Settings > Apps entry, --uninstall
build.rs          exe icon, larger main-thread stack
```

## Notes

- Windows Firewall may ask to allow the app on first run; mDNS needs UDP 5353.
- The Key Light API is local HTTP on port 9123 (`/elgato/lights`, `/elgato/accessory-info`).
  Temperature is sent in mireds (143–344); the UI converts to Kelvin.
- "Start with Windows" writes `HKCU\...\CurrentVersion\Run`, so it needs no admin rights and
  respects being switched off in Settings > Apps > Startup.

## License

[MIT](LICENSE)
