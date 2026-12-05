# Build TODO

## Phase 1: core runtime spike

- [x] Create the Rust package, daemon, CLI, and Unix-socket IPC.
- [x] Implement Ambient/Ready/Playing/Paused/Game Over and `status`, `play`, `ambient`, `toggle`, and `retry` commands.
- [x] Define a compositor adapter trait and publish state-change events to wallpapers.
- [x] Create a GTK3 + `gtk-layer-shell` background surface for Wayland.
- [x] Embed WebKitGTK (`webkit2gtk-4.1`) and load a local reference wallpaper.
- [x] Add focus-loss handling so active play pauses briefly and returns to Ambient.
- [x] Add the Flappy Bird reference wallpaper and initial state/message bridge.
- [x] Launch the runtime in Hyprland and confirm CLI `play`/`status` state changes; confirm Ctrl+C cleans up the IPC socket.
- [x] Visually confirm the wallpaper renders across the 1920×1080 background layer and the Ambient Play hint is visible.
- [ ] Verify physical Play hit-area, click-through, keyboard, and focus-loss behavior on Hyprland; workspace switching did not reliably trigger the focus callback, and no input injector is installed.
- [x] Reduce background work: make IPC event-driven, cap ambient/play rendering at 8/30 FPS, stop rendering while hidden, cap high-DPI canvas scale at 1.5×, and use WebKit's document-viewer cache model.
- [x] Sample debug-build resources: initial daemon-only Ambient was 21.7% of one core and 182,816 KiB RSS over 3s; after changes, daemon-only Ambient was 4.0% and 182,100 KiB over 3s, while the full process tree was 7.6% of one core and 232,084 KiB PSS over 3s. A brief Playing sample was 14.0% daemon CPU over 500ms.
- [x] Confirm fullscreen occlusion on Hyprland returns active play to Ambient when switching to a fullscreen workspace.
- [ ] Measure rendered frame rate; debug-build IPC socket readiness measured 40 ms, and NVIDIA GPU utilization sampled at 0% during 3 s Ambient and Playing intervals, which does not establish rendered FPS.

## Phase 2: runtime hardening and creator SDK

- [x] Inject the `window.Wallpaper` v1.0 bridge for lifecycle, visibility, configuration hooks, audio state, and play controls.
- [x] Serve wallpapers from a read-only, per-wallpaper `wallpaper://` origin with a network-isolated CSP and blocked external navigation.
- [x] Add persistent JSON storage scoped to each wallpaper ID with a 1 MiB cap.
- [x] Mute wallpaper audio outside Playing.
- [x] Detect fully covered wallpaper surfaces from Hyprland fullscreen and opaque tiled-window geometry; hide the WebView to stop rendering work.
- [x] Create one background surface per monitor and allow only one active monitor at a time, including monitor hotplug rebuilds.
- [x] Test persistent storage and the exact 1 MiB serialized-data boundary, including rejection and rollback when adding one byte over.
- [ ] Interactively validate WebKit persistence and verify monitor placement/hotplug with a second physical display; this session has one connected monitor.

## Phase 3: general HTML game runtime reliability

- [x] Load local HTML games from a validated manifest, using their own `wallpaper://` origin and storage scope.
- [x] Add creator workflows to scaffold a game, validate it, and run it on the desktop wallpaper.
- [x] Document runtime API, CSP restrictions, and local development workflow.
- [x] Enable common local game features: inline HTML code, same-origin data requests, workers, WebGL, and bundled WebAssembly.
- [x] Return to Ambient and retry the page when WebKit's game process terminates, with bounded backoff.
- [x] Scaffold and validate Canvas, DOM, and WebGL creator templates through the CLI.
- [ ] Interactively verify representative DOM and Canvas games, state transitions, focus/input handling, and failure recovery on Hyprland.

## Phase 4: packages and creator publishing

- [x] Add `gwtorectl pack`, `install`, `use`, and `remove` for `.gwp` packages.
- [x] Validate manifests, extract safely through a staging directory, enforce archive/file/content limits, and verify supplied SHA-256 checksums.
- [x] Document the package format, safety limits, and CLI workflow.
- [x] Add Canvas 2D, DOM memory-game, and WebGL wallpaper starter templates.

## Phase 5: game Store

- [x] Build the Store browse/preview/download/install flow for published games.
- [x] Add package update/replacement flow for installed games.
- [x] Build the Store creator submission flow: submit a GitHub repo or `.gwp` release URL, validate it, and route it for registry review.
- [x] Add the curated registry and its automated validation workflow.
- [x] Add a native GTK desktop Store for browsing, details, install/update, and creator submissions.

## Phase 6: compositor expansion

- [x] Add a Sway adapter using Sway IPC events and output/window geometry for focus and occlusion updates; it shares the GTK layer-shell surfaces.
- [ ] Add and physically validate River, KDE Plasma Wayland, and GNOME adapters.
