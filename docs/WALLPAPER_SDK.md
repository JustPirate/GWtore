# Wallpaper SDK v1.0

The runtime injects a read-only `window.Wallpaper` object before the wallpaper's scripts run. A wallpaper uses this bridge for lifecycle, visibility, mute, and persistent storage without calling host or compositor APIs directly.

## API

```ts
interface WallpaperSDK {
  readonly apiVersion: "1.0.0";
  readonly state: "ambient" | "ready" | "playing" | "paused" | "game_over";
  readonly config: Readonly<Record<string, unknown>>;
  readonly muted: boolean;

  onStateChange(
    callback: (nextState: string, previousState: string) => void
  ): () => void;
  onVisibilityChange(callback: (visible: boolean) => void): () => void;
  onConfigChange(
    callback: (config: Readonly<Record<string, unknown>>) => void
  ): () => void;
  onMuteChange(callback: (muted: boolean) => void): () => void;

  requestPlay(): void;
  reportGameOver(summary?: { score?: number; highScore?: number }): void;
  returnToAmbient(): void;
  registerPlayTarget(element: Element): () => void;

  storage: {
    get<T>(key: string): Promise<T | null>;
    set<T>(key: string, value: T): Promise<T>;
    remove(key: string): Promise<null>;
    clear(): Promise<null>;
  };
}
```

Event subscription methods return an unsubscribe function. `onVisibilityChange` and `onMuteChange` also invoke the callback once with the current value. `config` is an empty immutable object in this prototype; delivering user settings is planned separately. `reportGameOver` accepts an optional summary, while the current runtime uses the call to enter Game Over and does not yet display or persist the summary.

`registerPlayTarget` marks one DOM element as the clickable Play affordance while the wallpaper is ambient. The host tracks its position and size, and limits the interactive target to at most 512 × 128 CSS pixels and 32,768 pixels total. Other desktop clicks pass through to applications behind the wallpaper. A hidden target stops capturing clicks; calling the returned cleanup function restores the default Play area. While Playing or Game Over, the active wallpaper receives pointer input across the full surface.

```js
const playButton = document.querySelector("#play");
playButton.addEventListener("click", () => Wallpaper.requestPlay());
const unregisterPlayTarget = Wallpaper.registerPlayTarget(playButton);
// Later, when removing the button: unregisterPlayTarget();
```

## Persistent storage

Storage accepts JSON values and keys up to 512 UTF-8 bytes. The serialized store is limited to 1 MiB per wallpaper ID and is written atomically under `$XDG_DATA_HOME/gwtore/wallpaper-storage/` (or `~/.local/share/gwtore/wallpaper-storage/`). The host disables direct Web Storage access; use `Wallpaper.storage` so the size limit and origin scope are enforced.

```js
const best = await Wallpaper.storage.get("best-score") ?? 0;
await Wallpaper.storage.set("best-score", Math.max(best, score));
```

## Origin and content policy

Each wallpaper is served from its own manifest ID, such as `wallpaper://com.example.flappy-desktop/`. The read-only scheme handler rejects other hosts, traversal paths, and oversized assets. The CSP allows a game's local inline scripts/styles, same-origin fetches, workers, WebGL, and bundled WebAssembly; remote network access and frames remain blocked, and objects/forms are disallowed. External top-level navigation and popups are canceled by the host.

Bundle scripts, styles, fonts, images, audio, and data files with the wallpaper. Games can use ordinary inline scripts and styles and fetch their bundled data. Remote CDNs and API calls are blocked, so projects should include their dependencies locally.

## Current limitations

- `onVisibilityChange` reports WebKit document visibility. On Hyprland, fully covered monitors cause the host to hide their WebView, which also pauses the wallpaper's rendering work.
- If WebKit's game process terminates, the host returns to Ambient and retries loading after 1, 3, and 10 seconds. After three reload attempts without a stable 30-second run, automatic retries stop and the daemon logs the failure.
- Hyprland occlusion detection recognizes fullscreen clients and tiled-window geometry covering at least 99.9% of a monitor. Tiled clients are assumed opaque because Hyprland does not expose their effective opacity in the client snapshot used here.
- Each connected monitor gets a background surface, but this implementation has only been run on a single-monitor session so far. A second display is needed to verify monitor placement and hotplug behavior.
- A local project can be selected with `GWTore_WALLPAPER_DIR` or `gwtorectl dev`. Installed games can be selected with `gwtorectl use <wallpaper-id>` and take effect on the next daemon start.
- Configuration delivery and native score presentation are not implemented yet.
