# gwtore — Detailed Project Specification & Architecture

**Status:** Phase 5 CLI Store and registry workflow implemented; manual runtime validation and compositor expansion remain
**Target Platform:** Linux (Wayland / Hyprland first, compositor-agnostic core)  
**Primary Runtime Stack:** Rust + `gtk-layer-shell` + WebKitGTK (`webkit2gtk-4.1`)
**License:** MIT  
**Primary Focus:** Lightweight, interactive, playable gaming wallpapers  

---

## 1. Product Vision & Core Principles

**gwtore** combines a native Linux wallpaper runtime with a community-driven marketplace where creators publish lightweight mini-games and interactive experiences built with standard web technologies.

### Core Principles
1. **The wallpaper is the game:** Gameplay happens directly on the desktop background layer—never in a separate pop-up game window or external launcher.
2. **Ambient first, gameplay optional:** Idle behavior must feel like a normal animated wallpaper with minimal CPU, GPU, and RAM footprint.
3. **Explicit input opt-in:** Never steal keyboard or mouse focus unexpectedly. Gameplay starts only when the user clicks **Play** or invokes an explicit keybind/IPC command.
4. **Non-intrusive desktop etiquette:** Switching to another window or workspace immediately pauses gameplay and returns the wallpaper to Ambient mode. Audio is muted in Ambient mode by default.
5. **Web-native creator workflow:** Creators build with HTML, CSS, JavaScript, Canvas 2D, and WebGL rather than bundling heavy proprietary engines per wallpaper.
6. **Untrusted by default:** Downloaded wallpapers run inside an isolated, sandboxed web runtime with strict filesystem, network, and permission boundaries.
7. **Compositor independence:** Hyprland is the first target, but compositor-specific logic lives behind an adapter layer so KDE Plasma, GNOME, Sway, and other compositors can be added cleanly.

---

## 2. User Experience & State Machine

Every gaming wallpaper is governed by a strict lifecycle state machine managed by the `gwtore` runtime daemon.

### 2.1 States

| State | Visual & Audio Behaviour | Input Capture | Resource Profile |
|---|---|---|---|
| **AMBIENT** | Looping background animation; audio muted (unless user explicitly opts in) | None (`keyboard_interactivity = NONE`); mouse/clicks pass normally | Throttled FPS (e.g., 15–30 FPS); paused when occluded by fullscreen/tiled windows |
| **READY** | Subtle Play affordance visible (e.g., hover/empty-workspace indicator) | Pointer hover/click on Play button only (or IPC/keybind trigger) | Same as Ambient |
| **PLAYING** | Full game loop active; game audio enabled (respecting global mute/volume) | Keyboard & pointer captured on layer surface (`ON_DEMAND` / active focus) | Full target FPS (up to monitor refresh / 60 FPS) |
| **PAUSED** | Transitional state on focus loss; brief pause or immediate transition to Ambient | Released immediately | Drops back to Ambient throttling |
| **GAME_OVER** | Displays score / retry option for a configurable timeout (e.g., 5–10s), then cleanly returns to Ambient (wallpapers may optionally show a subtle high-score badge in Ambient) | Captures Retry/Exit while still focused | Drops to Ambient after timeout or focus loss |

### 2.2 State Transitions

```text
                  [Click Play / IPC `toggle-play`]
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

### 2.3 Desktop-Specific UX Details (Hyprland / Tiling WMs)
- **Triggering Play when windows cover the desktop:** In tiling window managers like Hyprland, windows often cover the Play button. Therefore, `gwtore` must support **two entry paths**:
  1. Clicking the on-wallpaper Play button (on an empty workspace or through gaps).
  2. Triggering via CLI / IPC (e.g., `gwtoredctl play` or `gwtoredctl toggle`), allowing users to bind a Hyprland shortcut (e.g., `SUPER + G`) or add a Waybar/AGS widget.
- **Occlusion & Battery Saving:** When a monitor is completely covered by a fullscreen window or opaque tiled layout, the runtime should pause or heavily throttle `requestAnimationFrame` / rendering so idle laptops do not waste GPU/battery cycles.
- **Multi-Monitor Behaviour:** Each connected monitor gets its own wallpaper surface, but **at most one monitor** may enter `PLAYING` mode at a time. Inactive/unfocused monitors remain in `AMBIENT` mode.

---

## 3. System Architecture

To prevent tight coupling to Hyprland or a single web engine, `gwtore` is divided into four decoupled subsystems:

```text
┌───────────────────────────────────────────────────────────────────┐
│                         UI / CLI / Store App                      │
│   (Browse Catalogue, Install/Update, Settings, Keybind Controls)  │
└───────────────────────────────┬───────────────────────────────────┘
                                │ Local IPC (Unix Socket / DBus)
┌───────────────────────────────▼───────────────────────────────────┐
│                        gwtore Core Daemon                         │
│  • State Machine (Ambient / Playing / Game Over / Occluded)       │
│  • Package Manager & Integrity Verifier                           │
│  • Resource Monitor & Audio Policy Controller                     │
└──────────┬────────────────────────────────────────┬───────────────┘
           │                                        │
┌──────────▼──────────────────────┐    ┌────────────▼───────────────┐
│   Compositor Adapter Layer      │    │   Embedded Web Runtime     │
│  • Wayland wlr-layer-shell      │    │  • Sandboxed WebView       │
│  • Hyprland / Sway IPC          │    │  • `wallpaper://` scheme   │
│  • Focus / Occlusion Signals    │    │  • `window.Wallpaper` SDK  │
│  • Future: River / KDE / GNOME  │    │  • FPS / Audio Controls    │
└─────────────────────────────────┘    └────────────────────────────┘
```

### 3.1 Core Daemon (`gwtored`)
- Runs as a single lightweight user systemd service or background process (`--user`).
- Manages active wallpaper configurations per monitor.
- Exposes a local Unix domain socket (plus a small CLI client `gwtorectl`) for instant state toggling, switching wallpapers, muting, and inspecting resource usage.
- Coordinates package installation, verification, and caching under XDG directories:
  - Config: `~/.config/gwtore/`
  - Installed wallpapers & cache: `~/.local/share/gwtore/`
  - Runtime socket: `$XDG_RUNTIME_DIR/gwtore.sock`

### 3.2 Compositor Adapter Layer
- **Primary Wayland backend (`wlr-layer-shell`):** Creates a surface on `ZWLR_LAYER_SHELL_V1_LAYER_BACKGROUND` anchored to all four edges (`top`, `bottom`, `left`, `right`), with `exclusive_zone = -1`.
- **Keyboard interactivity switching:**
  - `NONE` during `AMBIENT`.
  - `ON_DEMAND` (or `EXCLUSIVE` while active if required by compositor focus rules) during `PLAYING` and `GAME_OVER`.
- **Hyprland IPC integration:** Listens to Hyprland's event socket (`$HYPRLAND_INSTANCE_SIGNATURE/.socket2.sock`) for focus, workspace, fullscreen, and window events to detect occlusion and window switching.
- **Sway IPC integration:** Subscribes to workspace, window, and output events with `swaymsg`, queries output and tree geometry for focus/occlusion updates, and uses the same GTK layer-shell surfaces.
- **Generic Wayland fallback:** Other layer-shell compositors retain GTK keyboard-focus handling; dedicated focus/occlusion adapters remain future work.

### 3.3 Embedded Web Runtime
Runs wallpapers in a single shared embedded browser engine rather than spawning independent heavy browser instances per wallpaper.

#### Runtime Selection Criteria & Candidates
Before committing to a final engine, **Phase 1** will benchmark memory, CPU/GPU usage, startup latency, Wayland DMA-BUF stability, and sandboxing:

| Candidate | Pros | Cons / Risks |
|---|---|---|
| **WebKitGTK (`webkit2gtk-4.1` / `webkitgtk-6.0`) + `gtk-layer-shell` / `gtk4-layer-shell`** | Native Linux/Wayland integration, built-in `WebKitWebProcess` sandboxing, custom URI schemes, significantly lighter than Chromium (~60–120 MB typical), dev libraries already common on Linux (`webkit2gtk-4.1` + `gtk-layer-shell-0` present on target env) | WebGL/DMA-BUF quirks on certain Nvidia drivers; needs explicit FPS throttling |
| **CEF / Chromium Embedded / Electron** | Best JS/WebGL compatibility and DevTools | Very heavy idle RAM (150–300+ MB) and larger binary/runtime overhead; conflicts with lightweight goal |
| **Custom Minimal JS + Canvas Engine (e.g., QuickJS + Skia/SDL3)** | Extremely low RAM (~15–30 MB) | Drops standard HTML/CSS layout and browser DevTools, hurting creator accessibility |

**Selected Phase 1 Stack:** **Rust + `gtk-layer-shell` + `webkit2gtk-4.1`** (native packages already available on the target Linux/Hyprland environment, matching `cargo`/`rustc`), benchmarking idle/active RAM, CPU/GPU usage, FPS throttling, and occlusion behavior before finalizing the long-term runtime.

---

## 4. Creator Technology & Wallpaper SDK

Creators build wallpapers using standard web files: `index.html`, `style.css`, `script.js`, Canvas 2D / WebGL, and local assets.

### 4.1 Proposed `window.Wallpaper` JavaScript API
The runtime injects a lightweight, versioned bridge (`window.Wallpaper`) into the wallpaper context so creators never touch OS/Wayland internals.

```ts
interface WallpaperSDK {
  readonly apiVersion: string; // e.g., "1.0"
  readonly state: "ambient" | "playing" | "paused" | "game_over";
  readonly config: Record<string, unknown>; // User-customized settings

  // Lifecycle hooks registered by the wallpaper
  onStateChange(cb: (nextState: string, prevState: string) => void): void;
  onVisibilityChange(cb: (visible: boolean) => void): void;
  onConfigChange(cb: (newConfig: Record<string, unknown>) => void): void;

  // State transitions requested by the game
  requestPlay(): void;       // e.g., when clicking custom in-canvas Play UI
  reportGameOver(summary?: { score?: number; highScore?: number }): void;
  returnToAmbient(): void;

  // Persistent lightweight storage scoped ONLY to this wallpaper ID
  storage: {
    get<T>(key: string): Promise<T | null>;
    set<T>(key: string, value: T): Promise<void>;
  };

  // Optional audio state awareness
  readonly muted: boolean;
  onMuteChange(cb: (muted: boolean) => void): void;
}
```

### 4.2 Creator UX Principles
- **Graceful ambient degradation:** When `state === "ambient"`, creators should run AI/autopilot/ambient motion and avoid heavy particle simulations.
- **No external CDN dependencies:** Wallpapers must bundle all scripts, fonts, images, and audio locally inside the package so they work offline and pass strict CSP checks.
- **Configurable parameters:** Wallpapers can expose simple user settings in `manifest.json` (e.g., color theme, difficulty, ambient speed, game-over timeout).

---

## 5. Wallpaper Package Format

Wallpapers are distributed as standardized `.gwp` (or `.zip`) archives with a verified manifest at the root.

### 5.1 Directory Structure
```text
flappy-desktop.gwp (zip archive)
├── manifest.json          # Required metadata, permissions, and config schema
├── preview.png / .webp    # Store thumbnail & ambient preview
├── index.html             # Entry point
├── style.css              # Optional styles
├── script.js              # Game & ambient logic
└── assets/                # Local sprites, audio, shaders, fonts
    ├── bird.png
    └── flap.ogg
```

### 5.2 Proposed `manifest.json` Schema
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

---

## 6. Security & Isolation Model

Because wallpapers execute third-party JavaScript, every installed wallpaper is treated as **untrusted code**.

1. **Process & Origin Isolation:**
   - Served via a custom read-only scheme (e.g., `wallpaper://<wallpaper-id>/index.html`) rather than `file://`, preventing cross-wallpaper data leaks or local file probing.
   - Content Security Policy (`CSP`) enforced by the runtime:
     - Local inline HTML game code, same-origin assets/data, workers, and bundled WebAssembly are allowed.
     - `connect-src 'self' wallpaper:;` (remote network disabled by default).
     - `object-src 'none'; frame-src 'none';`
2. **Filesystem & System Sandboxing:**
   - Web process has zero arbitrary access to `$HOME`, environment variables, or shell execution.
   - `window.Wallpaper.storage` is sandboxed to a size-capped JSON store keyed per wallpaper ID (e.g., max 1 MB).
3. **Permission & Resource Guardrails:**
   - Wallpapers declaring `"network": true` (if ever supported later) require explicit user approval and clear badges in the store UI.
   - Runtime watchdog monitors memory usage and abnormal CPU spikes; runaway wallpapers can be suspended or killed safely without crashing `gwtored`.
4. **Package Verification:**
   - Packages downloaded via the catalogue include SHA-256 checksums verified before unpacking.
   - Archive extraction protects against path traversal (`../`) and zip-bomb size limits.

---

## 7. Distribution & Store Architecture (GitHub-Backed)

To eliminate server hosting costs while preserving a cohesive store UX, **Option B** (GitHub for package hosting + curated lightweight catalogue index) is the recommended direction:

```text
Creator Repo (GitHub)
  └── Publishes Release (flappy-desktop-v1.0.0.gwp + SHA-256)
         │
         ▼ (creator submits its URL in the gwtore Store)
Store validates package and submits a registry entry for review
         │
         ▼ (automated validation action)
Central Registry Repo (github.com/<org>/gwtore-registry)
  └── catalog.json (metadata, tags, version, download URL, sha256, preview URL)
         │
         ▼ (Fetched & cached locally by gwtore Store UI / CLI)
User Desktop (gwtore App / CLI)
  └── Store browses catalog → Downloads .gwp → Verifies SHA-256 → Installs
```

The Store has two creator-facing actions: users browse, preview, and download games; creators submit their own GitHub-hosted HTML games for the catalog. A creator packages the game as a `.gwp`, publishes it as a GitHub Release, then submits the repository or release URL from the Store. The Store validates the package and routes it through registry review before it appears for everyone to install. GitHub remains the package host; the Store is the place users discover, install, and submit games.

### Why Option B Works Well
- **Zero backend cost:** Static `catalog.json` served via GitHub Raw / Pages / CDN.
- **Built-in moderation & quality gate:** Automated GitHub Actions on registry PRs can validate `manifest.json`, check bundle size limits, scan permissions, and verify checksums before listing.
- **Creator ownership:** Creators keep their own repositories, issues, version history, and open-source licenses.

---

## 8. Phased Implementation Roadmap

### Phase 1 — Core Runtime Validation Spike (Foundation Implemented)
**Goal:** Prove that an HTML5 game can run smoothly as a Hyprland background wallpaper with low idle resource usage and clean state switching.
- Build a minimal Wayland `layer-shell` host + embedded WebView prototype.
- Implement the 5-state loop (`AMBIENT` $\to$ `PLAYING` $\to$ `GAME_OVER` $\to$ `AMBIENT`) plus CLI/IPC trigger and focus-loss auto-pause.
- Build the **Flappy Bird** reference wallpaper.
- Benchmark idle RAM, CPU%, GPU%, and occlusion throttling behavior.

### Phase 2 — Runtime & Creator SDK (`v0.2`)
- Finalize `window.Wallpaper` v1.0 SDK and inject bridge cleanly.
- Add multi-monitor surface management, audio muting policy, and occlusion detection.
- Add strict CSP + custom URI scheme sandboxing + per-wallpaper storage.

### Phase 3 — General HTML Game Runtime (`v0.3`, Foundation Implemented)
- Load arbitrary manifest-backed HTML/CSS/JavaScript games through the wallpaper runtime, with a distinct origin and storage scope for each game.
- Add creator workflows to scaffold a game, validate its manifest, and launch it on the desktop wallpaper for development.
- Verify representative DOM and Canvas games, input/state transitions, and failure recovery on Hyprland.
- Document supported APIs, sandbox limits, and debugging behavior.

### Phase 4 — Packages & Creator Publishing (`v0.4`, Implemented)
- Provide `gwtorectl pack`, `install`, `use`, and `remove` for `.gwp` archives, plus `init --template canvas|dom|webgl` starter projects.
- Validate manifests, safely extract through a staging directory, enforce archive/file/content limits, and compare supplied SHA-256 checksums before extraction.
- Support atomic package replacement through the Store update command.

### Phase 5 — Store Client & GitHub Registry (`v0.5`, CLI Implemented)
- Maintain the curated `registry/catalog.json` and validate catalog entries and package digests in GitHub Actions.
- Provide CLI browsing, search, preview, download, install, and update commands.
- Accept GitHub repository, release-page, or direct `.gwp` asset submissions; validate the package and open a registry-review issue.
- A native desktop Store UI remains future work.

### Phase 6 — Ecosystem & Platform Expansion (`v0.6+`, Sway Support Implemented)
- Add and test compositor adapters for River, KDE Plasma Wayland, and GNOME (where supported via layer protocols).
- Refine resource limits, high-score persistence, and community submission tooling.

---

## 9. Confirmed Architectural Decisions

All core initial product and technical decisions are now locked for Phase 1:

1. **Implementation Language & Runtime Stack (Phase 1):**
   - **Rust** daemon/host using **`gtk-layer-shell`** + **WebKitGTK (`webkit2gtk-4.1`)** (with benchmarking for RAM/CPU/GPU and occlusion throttling).
2. **Game-Over Idle Behavior:**
   - Clean return to **Ambient** after the game-over timeout; wallpapers may optionally display a subtle, unobtrusive high-score badge in Ambient mode.
3. **GitHub Distribution Model:**
   - **Option B:** GitHub Releases host `.gwp` packages + a central curated `catalog.json` registry repository with SHA-256 verification.
4. **Store & Control Form Factor:**
   - Lightweight native **GTK4** desktop browser paired with the **`gwtorectl`** CLI for keybinds, Waybar/AGS widgets, and scripting.
5. **Project Name & License:**
   - **`gwtore`** licensed under the **MIT License** (see `LICENSE`).

### Remaining Phase 1 Validation
- Confirm play-region click-through, keyboard capture, and focus loss behavior across supported Hyprland setups.
- Measure cold startup, active frame rate, and GPU use on more than one hardware configuration.
- Verify monitor placement and hotplug with a second physical display.
