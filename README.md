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

> **Current Stage:** The native Store can browse, preview, install, and update curated games. Creators can submit validated GitHub releases for review, and registry changes are checked in CI. Interactive compositor/input validation and additional compositor adapters remain open; see [`TODO.md`](TODO.md).

## Run the runtime foundation

Requires Rust/Cargo, a Wayland session with `XDG_RUNTIME_DIR` set, and development libraries visible to `pkg-config`: GTK 3, `gtk-layer-shell-0`, and `webkit2gtk-4.1`.

```sh
cargo run --bin gwtored
# In another terminal:
cargo run --bin gwtorectl -- status
cargo run --bin gwtorectl -- play
# Play using Space / click; ESC returns to Ambient.
cargo run --bin gwtorectl -- toggle
cargo run --bin gwtorectl -- ambient
```

The daemon listens on `$XDG_RUNTIME_DIR/gwtore.sock`. In Ambient, only the small Play affordance captures pointer input; the rest of the desktop remains click-through. Starting play requests focus, and focus loss returns gameplay to Ambient. Press Ctrl+C in the daemon terminal to stop it.

### Run an HTML game project

```sh
gwtorectl init ./my-wallpaper org.example.my-wallpaper
gwtorectl init ./my-dom-game org.example.my-dom-game --template dom
gwtorectl init ./my-webgl-wallpaper org.example.my-webgl --template webgl
gwtorectl validate ./my-wallpaper
# Stop any running gwtored first, then launch the project on the wallpaper:
gwtorectl dev ./my-wallpaper
```

The project manifest selects the HTML entry file and wallpaper ID. `dev` runs the project in the same isolated WebKit runtime and stops when you press Ctrl+C; restart it after editing files. The runtime supports local inline code, bundled data requests, Canvas/WebGL, and local game assets while blocking remote network access.

### Package and install a game

```sh
gwtorectl pack ./my-wallpaper
# The pack command prints the SHA-256 digest. Supply it when installing:
gwtorectl install ./org.example.my-wallpaper-0.1.0.gwp --sha256 SHA256_FROM_PACK_OUTPUT
gwtorectl use org.example.my-wallpaper
gwtored
```

`pack` writes a `.gwp` ZIP beside the project by default. Install extracts into a staging directory, checks the package and manifest, then commits it under `$XDG_DATA_HOME/gwtore/wallpapers/`. `use` selects an installed game for the next daemon start. Stop `gwtored` before installing, selecting, or removing packages. Remove a game with `gwtorectl remove org.example.my-wallpaper`; removing the selected game returns the next daemon start to the built-in Flappy wallpaper. See [`docs/PACKAGES.md`](docs/PACKAGES.md) for package limits and details.

### Open the Store

```sh
cargo run --bin gwtore-store
```

The GTK desktop Store uses the curated catalog, shows package details and install/update state, and submits GitHub releases for registry review. Set `GWTore_CATALOG_URL` to an HTTPS catalog URL or a local catalog file to use a different registry.

---

## Build sequence

1. **HTML game engine:** Run ordinary manifest-backed HTML games as wallpapers; input and compatibility validation remains open.
2. **Packages — implemented:** Safe `.gwp` packing, installation, selection, and removal, with Canvas, DOM, and WebGL starter templates.
3. **Store — implemented:** Browse, preview, install, and update catalog games in the native GTK desktop Store or CLI; submit validated GitHub releases for registry review.

The runtime foundation already includes CLI controls, the `window.Wallpaper` SDK, per-game origins and storage, ambient audio muting, click-through Play controls, and Hyprland occlusion handling. Progress and remaining validation are tracked in [`TODO.md`](TODO.md).

---

## How It Works: State Machine

Every wallpaper is managed by a deterministic lifecycle state machine inside the `gwtore` daemon:

```text
 AMBIENT ── pointer enters Play ──► READY ── click / CLI ──► PLAYING
    ▲                                 │                         │
    └──────── pointer leaves ─────────┘                         ├─ focus loss ─► PAUSED ─► AMBIENT
                                                                └─ collision ─► GAME_OVER
                                                                                   ├─ 6s timeout ─► AMBIENT
                                                                                   └─ retry ──────► PLAYING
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
│                   GTK3 Store UI  /  gwtorectl CLI                 │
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
│  • Hyprland / Sway IPC           │    │  • `wallpaper://` URI      │
│  • `wl_keyboard::leave` fallback│    │  • `window.Wallpaper` SDK  │
│  • Future: River / KDE / GNOME  │    │  • FPS / Mute Controllers  │
└─────────────────────────────────┘    └────────────────────────────┘
```

### Chosen Technology Stack

| Layer | Selection | Notes |
| :--- | :--- | :--- |
| **Core Daemon & CLI** | **Rust** (`gwtored`, `gwtorectl`) | Low memory overhead, safe concurrency, fast startup |
| **Wayland Layer Surface** | **`gtk-layer-shell`** | Places surfaces on `ZWLR_LAYER_SHELL_V1_LAYER_BACKGROUND` with dynamic keyboard interactivity |
| **Embedded Web Engine** | **WebKitGTK (`webkit2gtk-4.1`)** | Process-isolated `WebKitWebProcess`, native Wayland rendering, custom URI schemes (to be benchmarked in Phase 1) |
| **Store Desktop UI** | GTK 3 | Native browse, details, install/update, and creator submission |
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

### `window.Wallpaper` SDK (v1.0)

The runtime injects the versioned `window.Wallpaper` bridge at document start so games react to desktop state without touching OS or Wayland internals:

```js
window.Wallpaper.onStateChange((nextState) => {
  if (nextState === "ambient") {
    enterAutopilotMode();
  } else if (nextState === "playing") {
    startInteractiveGame();
  }
});

window.Wallpaper.onVisibilityChange((visible) => {
  if (!visible) pauseAmbientSimulation();
});

await window.Wallpaper.storage.set("best-score", currentScore);
const bestScore = await window.Wallpaper.storage.get("best-score");

// When the player loses:
window.Wallpaper.reportGameOver({ score: currentScore, highScore: bestScore });
```

The bridge also exposes `requestPlay()`, `returnToAmbient()`, `config`, `onConfigChange()`, `muted`, and `onMuteChange()`. Storage is persistent JSON scoped to the wallpaper origin and capped at 1 MiB. See [`docs/WALLPAPER_SDK.md`](docs/WALLPAPER_SDK.md) for the API contract and current prototype limits.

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
- **Network-isolated Content Security Policy (CSP):** Games can use inline code and local asset/data requests; remote network calls, frames, and objects are blocked by default.
- **No Host Filesystem Access:** Web processes cannot browse `$HOME`, read environment variables, or spawn shell commands.
- **Scoped Persistence:** `window.Wallpaper.storage` exposes only a size-capped per-wallpaper store.
- **Verified Packages:** `.gwp` archives are validated against path traversal / zip bombs and verified with SHA-256 checksums before installation.

---

## GitHub-Backed Distribution

**gwtore** uses GitHub Releases for zero-cost package hosting paired with a curated registry index (**Option B**):

```text
Creator GitHub Repo (.gwp Release + SHA-256)
        │
        ▼ (creator submits the repo/release URL through the Store)
Store validates package → registry review
        │
        ▼ (automated CI validation)
Central Curated Registry (catalog.json)
        │
        ▼
Store browse / preview / download
        │
        ▼ (Verifies SHA-256 → Installs)
User Desktop
```

Creators package their GitHub-hosted HTML game as a `.gwp` release, then run `gwtorectl store submit <repository-or-release-url>` to validate the package and open a review issue. Players browse and download approved games through `gwtorectl store`; the curated catalog is checked automatically when changed.

---

## Roadmap

- [x] **Phase 0 — Architecture & Specification:** State machine, SDK contract, package schema, security model, and stack selection ([`docs/PROJECT_SPEC.md`](docs/PROJECT_SPEC.md)).
- [ ] **Phase 1 — Core Runtime Spike:** Runtime, CLI, and Flappy Bird foundation are implemented; remaining input/focus and hardware measurements are tracked in [`TODO.md`](TODO.md).
- [x] **Phase 2 — Runtime Hardening & SDK:** `window.Wallpaper` v1.0 bridge, `wallpaper://` scheme + CSP sandbox, occlusion throttling, and multi-monitor surface management implemented. Hardware validation remains in [`TODO.md`](TODO.md).
- [ ] **Phase 3 — General HTML Game Runtime:** Run manifest-backed HTML/CSS/JavaScript games on the wallpaper, with creator `init`, `validate`, and `dev` workflows; broader compatibility validation is in progress.
- [x] **Phase 4 — Packages & Creator Publishing:** Pack, install, select, and remove validated `.gwp` games with safe extraction, checksums, and Canvas/DOM/WebGL templates.
- [x] **Phase 5 — Store & GitHub Registry (CLI):** Browse, preview, download, and install games; accept creator GitHub repo/release submissions and validate registry updates in CI.
- [ ] **Phase 6 — Compositor Expansion:** Sway adapter implemented; River, KDE Plasma Wayland, and GNOME adapters and physical validation remain.

---

## Repository Structure

```text
.
├── src/
│   ├── bin/               # gwtored daemon and gwtorectl CLI
│   ├── daemon.rs          # GTK layer surface, WebKit host, and Unix socket IPC
│   └── state.rs           # Ambient/Ready/Playing/Paused/Game Over state machine
├── wallpapers/
│   └── flappy/            # Canvas 2D Phase 1 reference wallpaper
├── docs/
│   └── PROJECT_SPEC.md    # Detailed product & technical architecture specification
├── TODO.md                # Tracked implementation checklist
├── Cargo.toml             # Rust package and binaries
├── Cargo.lock             # Resolved Rust dependencies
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
