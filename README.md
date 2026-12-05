<div align="center">

# gwtore

**Lightweight, playable HTML5/JS games running natively as your Linux desktop wallpaper.**

[![Status](https://img.shields.io/badge/status-spec%20locked%20(v0.2)-blue.svg)](docs/PROJECT_SPEC.md)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20Wayland%20%2F%20Hyprland-informational.svg)](docs/PROJECT_SPEC.md#1-product-vision--core-principles)
[![Runtime](https://img.shields.io/badge/stack-Rust%20%2B%20WebKitGTK%20%2B%20GTK4-orange.svg)](docs/PROJECT_SPEC.md#3-system-architecture)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)

[Overview](#overview) •
[State Machine](#how-it-works-state-machine) •
[Architecture](#system-architecture) •
[Creator SDK](#creator-experience--sdk) •
[Security](#security--isolation) •
[Distribution](#github-backed-distribution) •
[Roadmap](#roadmap) •
[Full Spec](docs/PROJECT_SPEC.md)

</div>

---

## Overview

**gwtore** is a Linux-first gaming wallpaper runtime and open creator marketplace designed initially for **Wayland / Hyprland**.

Unlike traditional animated wallpaper tools or standalone game launchers, **the wallpaper itself is the game**:

- **Ambient Mode by Default:** Your wallpaper behaves like a calm, low-overhead animated background. Keyboard and mouse controls are never hijacked, and audio is muted by default.
- **Play on Demand:** Click the subtle on-wallpaper **Play** button—or press a Hyprland keybind via `gwtorectl`—to transition the wallpaper seamlessly into an interactive game.
- **Non-Intrusive Auto-Pause:** Switch to another window or workspace and gameplay pauses immediately, returning the desktop to its quiet ambient state.
- **Built for Web Creators:** Creators build 2D/WebGL experiences using familiar **HTML, CSS, JavaScript, and HTML5 Canvas** without bundling heavy game engines into every wallpaper.
- **Zero-Cost Open Marketplace:** Packages are hosted on **GitHub Releases** and indexed through a lightweight curated registry with SHA-256 verification.

> **Current Stage:** Specification Locked (`v0.2`) — Ready for Phase 1 implementation (Wayland `wlr-layer-shell` + WebKitGTK prototype with a reference Flappy Bird wallpaper). See [`docs/PROJECT_SPEC.md`](docs/PROJECT_SPEC.md) for the complete technical design.

---

## Planned Features

- **Low Idle Footprint:** Throttled ambient frame rates (e.g., 24–30 FPS) and automatic render pausing when covered by fullscreen or opaque tiled windows.
- **Two Ways to Play:** Launch gameplay via an on-wallpaper Play control or via CLI/IPC (`gwtorectl toggle`) for tiling WM keybinds and Waybar/AGS widgets.
- **Audio Etiquette:** Muted in Ambient mode by default; active audio only during gameplay (with global mute/volume control).
- **Multi-Monitor Support:** Dedicated background layer per monitor, with at most one active playable monitor at a time.
- **Customizable Wallpapers:** Creators can declare user-tunable settings (speed, theme, timeouts) directly in `manifest.json`.
- **Native Store & CLI:** Lightweight native **GTK4** wallpaper browser paired with the **`gwtorectl`** CLI.

---

## How It Works: State Machine

Every wallpaper is managed by a deterministic lifecycle state machine inside the `gwtore` daemon:

```text
                  [Click Play / `gwtorectl toggle`]
   ┌─────────┐ ─────────────────────────────────────► ┌───────────┐
   │ AMBIENT │                                        │  PLAYING  │
   └─────────┘ ◄───────────────────────────────────── └───────────┘
        ▲        [App switch / Focus loss / `ESC`]          │
        │                                                   │ [Player loses]
        │         [Timeout expires OR Focus lost]           ▼
        └──────────────────────────────────────────── ┌───────────┐
                                                      │ GAME_OVER │
                                                      └───────────┘
                                                            │
                                          [Click Retry / Key]
                                                            └──► PLAYING
```

| State | Visual & Audio Behaviour | Input Capture | Resource Profile |
| :--- | :--- | :--- | :--- |
| **AMBIENT** | Looping ambient animation; audio muted | None (`keyboard_interactivity = NONE`) | Throttled FPS; paused when occluded |
| **READY** | Subtle Play affordance visible | Pointer hover/click on Play or IPC trigger | Same as Ambient |
| **PLAYING** | Full game loop & audio active | Keyboard & pointer captured on active layer | Full target FPS (up to 60 FPS) |
| **PAUSED** | Brief pause / return on focus loss | Released immediately | Drops to Ambient throttling |
| **GAME_OVER** | Displays score/retry for timeout (e.g., 5–10s), then cleanly returns to Ambient (optional subtle high-score badge) | Captures Retry/Exit while focused | Drops to Ambient on timeout/blur |

---

## System Architecture

The core runtime is decoupled from Hyprland so future Wayland compositors (Sway, River, KDE Plasma, GNOME) can be supported through adapters:

```text
┌───────────────────────────────────────────────────────────────────┐
│                   GTK4 Store UI  /  gwtorectl CLI                 │
│     (Browse Catalogue, Install/Update, Settings, WM Keybinds)     │
└───────────────────────────────┬───────────────────────────────────┘
                                │ Local IPC (Unix Socket)
┌───────────────────────────────▼───────────────────────────────────┐
│                        gwtored Core Daemon                        │
│  • Lifecycle State Machine (Ambient / Playing / Game Over)        │
│  • Package Manager & SHA-256 Integrity Verifier                   │
│  • Resource Watchdog & Audio Policy Controller                    │
└──────────┬────────────────────────────────────────┬───────────────┘
           │                                        │
┌──────────▼──────────────────────┐    ┌────────────▼───────────────┐
│   Compositor Adapter Layer      │    │   Embedded Web Runtime     │
│  • Wayland wlr-layer-shell      │    │  • Sandboxed WebKitGTK     │
│  • Hyprland IPC focus/occlusion │    │  • `wallpaper://` URI      │
│  • `wl_keyboard::leave` fallback│    │  • `window.Wallpaper` SDK  │
│  • Future: Sway / KDE / GNOME   │    │  • FPS / Mute Controllers  │
└─────────────────────────────────┘    └────────────────────────────┘
```

### Chosen Technology Stack

| Layer | Selection | Notes |
| :--- | :--- | :--- |
| **Core Daemon & CLI** | **Rust** (`gwtored`, `gwtorectl`) | Low memory overhead, safe concurrency, fast startup |
| **Wayland Layer Surface** | **`gtk-layer-shell`** | Places surfaces on `ZWLR_LAYER_SHELL_V1_LAYER_BACKGROUND` with dynamic keyboard interactivity |
| **Embedded Web Engine** | **WebKitGTK (`webkit2gtk-4.1`)** | Process-isolated `WebKitWebProcess`, native Wayland rendering, custom URI schemes (to be benchmarked in Phase 1) |
| **Store Desktop UI** | **GTK4** | Lightweight native Linux catalogue browser & settings UI |
| **Wallpaper Content** | **HTML5 Canvas / WebGL / JS / CSS** | Accessible web technologies; 2D-first focus |

---

## Creator Experience & SDK

Creators develop wallpapers as self-contained web projects packaged into a standardized `.gwp` (zip) archive:

```text
flappy-desktop.gwp
├── manifest.json          # Metadata, runtime hints, permissions, user settings
├── preview.png            # Store thumbnail & preview
├── index.html             # Entry point
├── style.css              # Styling
├── script.js              # Ambient + gameplay logic
└── assets/                # Local sprites, audio, fonts, shaders
```

### `window.Wallpaper` SDK (Design Preview)

The runtime injects a versioned `window.Wallpaper` bridge so games react cleanly to desktop state without touching OS or Wayland internals:

```js
window.Wallpaper.onStateChange((nextState) => {
  if (nextState === "ambient") {
    enterAutopilotMode();
  } else if (nextState === "playing") {
    startInteractiveGame();
  }
});

// When the player loses:
window.Wallpaper.reportGameOver({ score: currentScore, highScore });
```

<details>
<summary><strong>Example <code>manifest.json</code></strong></summary>

```json
{
  "schema_version": 1,
  "id": "com.example.flappy-desktop",
  "name": "Flappy Desktop",
  "version": "1.0.0",
  "description": "Ambient flying bird wallpaper that turns into playable Flappy Bird on demand.",
  "category": "arcade",
  "author": {
    "name": "Creator Name",
    "github": "creator-handle"
  },
  "license": "MIT",
  "entry": "index.html",
  "preview": "preview.png",
  "runtime": {
    "min_api_version": "1.0",
    "renderer": "canvas2d",
    "ambient_fps": 24,
    "play_fps": 60
  },
  "input": {
    "keyboard": ["Space", "ArrowUp"],
    "mouse": ["left_click"],
    "supports_ambient_click_play": true
  },
  "permissions": {
    "audio": true,
    "local_storage": true,
    "network": false
  },
  "settings": {
    "ambient_speed": {
      "type": "number",
      "default": 1.0,
      "min": 0.5,
      "max": 2.0,
      "label": "Ambient Flight Speed"
    },
    "game_over_timeout_sec": {
      "type": "integer",
      "default": 6,
      "min": 2,
      "max": 30,
      "label": "Return to Ambient Delay (s)"
    }
  }
}
```

</details>

---

## Security & Isolation

Downloaded wallpapers are treated as **untrusted code** from day one:

- **Custom Origin Isolation:** Served over a read-only `wallpaper://<wallpaper-id>/` URI scheme (never `file://`).
- **Strict Content Security Policy (CSP):** `default-src 'self' wallpaper:; connect-src 'none'; object-src 'none';` — external network calls and remote script loading are blocked by default.
- **No Host Filesystem Access:** Web processes cannot browse `$HOME`, read environment variables, or spawn shell commands.
- **Scoped Persistence:** `window.Wallpaper.storage` exposes only a size-capped per-wallpaper store.
- **Verified Packages:** `.gwp` archives are validated against path traversal / zip bombs and verified with SHA-256 checksums before installation.

---

## GitHub-Backed Distribution

**gwtore** uses GitHub Releases for zero-cost package hosting paired with a curated registry index (**Option B**):

```text
Creator GitHub Repo (.gwp Release + SHA-256)
        │
        ▼ (PR + automated CI validation)
Central Curated Registry (catalog.json)
        │
        ▼ (Fetched by GTK4 Store / gwtorectl)
User Desktop (Downloads from GitHub Releases → Verifies SHA-256 → Installs)
```

---

## Roadmap

- [x] **Phase 0 — Architecture & Specification:** State machine, SDK contract, package schema, security model, and stack selection ([`docs/PROJECT_SPEC.md`](docs/PROJECT_SPEC.md)).
- [ ] **Phase 1 — Core Runtime Spike:** Rust + `gtk-layer-shell` + `webkit2gtk-4.1` daemon, CLI toggle, focus-loss auto-pause, RAM/CPU/GPU benchmarks, and Flappy Bird reference wallpaper.
- [ ] **Phase 2 — Runtime Hardening & SDK:** Finalized `window.Wallpaper` v1.0 bridge, `wallpaper://` scheme + CSP sandbox, occlusion throttling, multi-monitor management.
- [ ] **Phase 3 — Packaging & Creator CLI:** `gwtorectl` creator tools (`init`, `dev`, `validate`, `pack`) and starter templates.
- [ ] **Phase 4 — Store & GitHub Registry:** Central `catalog.json` validator + lightweight native GTK4 store browser.
- [ ] **Phase 5 — Compositor Expansion:** Verification and adapters for Sway, River, KDE Plasma Wayland, and GNOME.

---

## Repository Structure

```text
.
├── docs/
│   └── PROJECT_SPEC.md    # Detailed product & technical architecture specification
├── .gitignore
├── LICENSE                # MIT License
└── README.md
```

---

## Documentation

- [`docs/PROJECT_SPEC.md`](docs/PROJECT_SPEC.md) — Complete specification, runtime evaluation matrix, SDK interfaces, package format, and confirmed architectural decisions.

---

## License

Distributed under the **MIT License**. See [`LICENSE`](LICENSE) for more information.
