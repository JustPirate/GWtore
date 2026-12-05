# Product

<!-- impeccable:product-schema 1 -->

## Platform

Native Linux desktop — Japanese High-density Release Index

## Users

Linux desktop users who want to discover and install opt-in playable games that run as their wallpaper. Creators publish game packages as GitHub Releases and submit them for registry review.

## Product Purpose

Gwtore runs HTML games as desktop wallpapers. The Store helps players browse and search the curated catalog, inspect game details and previews, and install or update packages. Creators can submit GitHub releases for review.

## Positioning

Gameplay happens on the desktop background itself and is explicitly started by the user, rather than opening a separate game window. Packages are isolated web content served by the runtime and distributed through GitHub Releases with catalog SHA-256 verification.

## Operating Context

The Store is a native Linux desktop window, used alongside the gwtore wallpaper daemon. Its confirmed workflows are catalog browsing/search, game details and preview, install/update, and creator GitHub submission.

## Capabilities and Constraints

- The existing application uses Rust, GTK 3, WebKitGTK, and `gtk-layer-shell`.
- The CLI Store reads a curated JSON catalog and supports package browse, preview, install, update, and creator submission flows.
- Installed wallpaper packages are validated and downloaded package checksums are verified.
- The runtime blocks remote game networking; game resources must be bundled locally.
- No published entries are currently present in `registry/catalog.json`.

## Evidence on Hand

- Shared Store implementation: `src/store.rs`
- Package validation and installation: `src/archive.rs`
- Curated catalog: `registry/catalog.json`
- Store documentation: `docs/PACKAGES.md`
- No published catalog entries or creator-provided visual assets are present yet.

## Product Principles

- Keep discovery and package management native to the Linux desktop.
- Never imply a game is published or available when the catalog has no entries.
- Make package identity, version, availability, and update state clear before installation.
- Keep creator submissions reviewable and distinct from catalog publication.
- Preserve the opt-in, wallpaper-first gameplay model.
