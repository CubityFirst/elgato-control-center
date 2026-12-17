# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

<!-- Closest schema value: the app is a native Windows 11 tray app drawn with Rune (Rust, GPU-rendered), not a website and not iOS/Android. -->

## Users

The author, at their own desk on Windows 11. They open the tray popover a few times a day to switch their Elgato Key Light(s) on or off and adjust brightness and colour temperature around video calls, recording or streaming.

## Product Purpose

A small tray app that finds Elgato Key Lights on the local network and controls them without Elgato's own Control Center: per-light power, brightness (3–100 %) and colour temperature (2900–7000 K). Success is reaching the light, changing it, and getting back to work in a couple of seconds.

## Positioning

Lightweight and local: a single portable `.exe` that lives in the tray, opens as a popover beside its icon, and talks straight to the lights over their local HTTP API. No account, no cloud, no full window.

## Operating Context

- Opened by left-clicking the tray icon (often in the Windows 11 overflow area); also by launching the app again. Closes on Esc or when focus leaves.
- Used mid-task, often just before or during a call, so speed and glanceability matter more than depth.
- Lights may sit on another subnet, be offline, or answer slowly; discovery can take a few seconds.
- The tray menu offers Open, All lights on/off, Rescan network, Start with Windows, Quit.

## Capabilities and Constraints

- Discovery via mDNS (`_elg._tcp`); manual add by IP (`host` or `host:port`).
- Lights are keyed by serial number so DHCP moves are followed.
- States a light can be in: on, off, offline (unreachable), plus scanning and add-failed states in the popover.
- Built with Rune pinned to one pre-release revision; lean feature set (no offscreen layer effects unless added).
- Not affiliated with or endorsed by Elgato or Corsair; must not imply it is an official product.

## Brand Commitments

None. The name "Elgato Control Center (mini)" and the disc/ring tray glyph are free to change.

## Evidence on Hand

- One real light on the author's network: "Elgato Key Light DD93".
- No screenshots, testimonials or other assets.

## Product Principles

1. Seconds, not minutes: the common change (power, brightness) is one click or one drag.
2. Honest state: what the popover shows is what the light is doing, including offline.
3. Stay out of the way: a popover, not a window; it closes as soon as attention moves on.
4. Keyboard and screen reader complete.

## Accessibility & Inclusion

Every control reachable by keyboard with visible focus, and named for screen readers (UI Automation).
