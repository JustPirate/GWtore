# gwtore — Linux Gaming Wallpaper Store

> Lightweight, playable HTML5/JS games running natively as your Linux desktop wallpaper (Wayland / Hyprland first).

## Overview

**gwtore** turns your desktop wallpaper into an interactive experience without separating you from your desktop workflow:

- **Ambient Mode (Default):** Behaves like a low-overhead animated wallpaper. Keyboard/mouse game controls are not captured, and audio is muted by default.
- **Play Mode (Explicit Opt-In):** Triggered via an on-wallpaper **Play** button or a Hyprland keybind/IPC command. Gameplay and input become active on the wallpaper layer itself.
- **Automatic Pause & Return:** Switching focus to any application automatically pauses gameplay and transitions cleanly back to Ambient mode.
- **Creator-Friendly:** Built around standard web technologies (**HTML5 Canvas, CSS, JavaScript, WebGL**) packaged in a standardized archive and distributed via GitHub Releases.

## Documentation

- [Detailed Project Specification](docs/PROJECT_SPEC.md) — Architecture, state machine, runtime evaluation, Creator SDK (`window.Wallpaper`), package format, security model, GitHub distribution design, and phased roadmap.

## Project Status

**Stage:** Specification Locked (v0.2) — Ready for Phase 1 Implementation  
**Stack:** Rust + `gtk-layer-shell` + WebKitGTK (`webkit2gtk-4.1`), GTK4 store UI + `gwtorectl` CLI, MIT License  
**Next Milestone:** Phase 1 — Wayland `wlr-layer-shell` + WebKitGTK prototype with a playable Flappy Bird wallpaper.
