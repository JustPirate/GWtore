# Game packages (`.gwp`)

A `.gwp` is a ZIP archive containing the project files at its root, including `manifest.json` and its HTML entry. `gwtorectl pack` validates the project, omits `.git`, rejects symlinks, creates the archive, and prints its SHA-256 digest.

`gwtorectl init <directory> [reverse.domain.id] --template <canvas|dom|webgl>` creates a starter project. Canvas is the default. The DOM template is a small memory game with no idle animation loop; the WebGL template draws a low-power procedural twilight scene and adjusts its frame rate with the runtime state.

```sh
gwtorectl pack ./my-wallpaper
# Default output: ./org.example.my-wallpaper-0.1.0.gwp
```

## Install, select, and remove

```sh
gwtorectl install ./org.example.my-wallpaper-0.1.0.gwp --sha256 SHA256_FROM_PACK_OUTPUT
gwtorectl use org.example.my-wallpaper
gwtored
gwtorectl remove org.example.my-wallpaper
```

The checksum argument is optional for a local archive, but package catalogs and release downloads should always supply their trusted expected digest. The installer computes and prints the archive digest either way. A supplied digest must be 64 hexadecimal characters and match before extraction starts.

Installation extracts into a private staging directory under `$XDG_DATA_HOME/gwtore/wallpapers/`, validates the extracted manifest and entry, then renames the complete project into its ID directory. `use` records the selection under `$XDG_CONFIG_HOME/gwtore/active-wallpaper`; the runtime reads it at startup. `GWTore_WALLPAPER_DIR` overrides this selection for local development. Stop `gwtored` before installing, selecting, or removing a package. Removing the selected package returns the next daemon start to the built-in Flappy wallpaper.

An ID can only be installed once at a time; use `gwtorectl store update` to atomically replace an installed version with a newer version.

## Store and creator submissions

Browse and install published packages with `gwtorectl store list`, `search`, `show`, `preview`, `install`, and `update`. The default catalog is the curated `registry/catalog.json`; use `--catalog <URL-or-path>` to work with another catalog.

Launch the native GTK Store with `cargo run --bin gwtore-store`. The bundled Flappy Desktop game is listed alongside curated releases and is available without a download. Set `GWTore_CATALOG_URL` to an HTTPS catalog URL or a local catalog file to use another registry. Install and update actions verify the catalog SHA-256 and package metadata before changing installed files; stop `gwtored` first. **Use as wallpaper** switches to the selected installed or bundled game immediately, restarting `gwtored` with that game when needed.

Creators can submit a public GitHub repository, release page, or direct `.gwp` release-asset URL:

```sh
gh auth login
gwtorectl store submit https://github.com/owner/game
```

The command resolves the latest release (or the selected release), downloads its sole `.gwp` asset, validates the archive and manifest without installing it, and opens a registry-review issue with the package digest. When a release has multiple `.gwp` assets, submit the direct asset URL. This requires `curl` and an authenticated GitHub CLI (`gh`).

Registry pull requests are checked by `.github/workflows/validate-registry.yml`. The workflow validates catalog structure and downloads every listed package to verify its digest and ensure the package ID, name, and version match the catalog. Entries use schema version 1:

```json
{
  "schema_version": 1,
  "wallpapers": []
}
```

## Safety limits

- Compressed archive: at most 128 MiB.
- Files: at most 4,096 entries; each regular file is at most 32 MiB.
- Total uncompressed file contents: at most 256 MiB.
- Package file paths must be relative, ASCII, URL-safe paths. Absolute paths, `.`/`..` traversal, backslashes, duplicate entries, symlinks, and special file types are rejected.
- Extracted file permissions are set by the installer; executable bits and symlinks from the archive are never restored.
- The extracted project must pass the same manifest validation as `gwtorectl validate`, including the current network permission restrictions.
