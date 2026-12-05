---
version: 1
slug: "src-bin-gwtore-store-rs"
primary_target: "src/bin/gwtore-store.rs"
related_targets: []
---

# Store surface

## Scope and visitor mode

One native GTK 3 desktop window for the curated Gwtore game Store. Mode: Operate.

## Audience and task

Linux desktop players browse/search releases, inspect package facts and preview, install or update verified packages, and opt into setting an installed wallpaper. Creators submit a GitHub release URL for registry review.

## Content and constraints

Use the live curated catalog and installed package state; the catalog is currently empty. Never invent published games or availability. Package downloads must retain SHA-256 and manifest validation. Install/update must report when the wallpaper daemon needs to stop. GitHub submission requires `gh` authentication. Preview links open externally.

## Direction contract

THESIS: A compact release index makes real package state scannable; refuse promotional game tiles that obscure version, availability, and install status.

OWN-WORLD: Japanese High-density Release Index: white and ink, utility red (#e60012), light/mid/dark grays, fine dividers, compact sans typography, tabular package facts, and tightly grouped native GTK controls. Red marks selection, focus, and primary actions.

STORY: Browse or filter verified catalog entries. Selecting one reveals its real description, tags, preview/source links, version, checksum, and installed/update state. Install, update, and creator submission each return explicit success or recovery guidance. The empty catalog state says so and points to submission without implying a release exists.

FIRST VIEWPORT: At desktop width, use a 205px left navigation rail, central browse work area, and 310px persistent details pane. The center stacks a strong title/status line, search, compact filters, and a bordered release index. Place the truthful empty state inside that index; on populated catalogs, use dense selectable rows. Keep version/state visible per row and package metadata in the right pane. Browse, Installed, and Submit remain discoverable in the rail.

FORM: Japanese High-density Release Index, selected challenger `japanese-high-density-web`, outside the seven grounded candidates. Seed reference: `seed:6f5b282ba2c24ce7`.

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
