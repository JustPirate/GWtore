---
name: gwtore Store
description: A compact native release index for verified desktop-wallpaper games.
colors:
  utility-red: "#E60012"
  utility-red-hover: "#C90010"
  state-red: "#C4000E"
  selection-wash: "#FCE9E9"
  window-gray: "#F2F2F2"
  sidebar-gray: "#E9E9E9"
  index-heading-gray: "#E8E8E8"
  paper: "#FFFFFF"
  row-hover-gray: "#F4F4F4"
  control-hover-gray: "#E5E5E5"
  ink: "#111111"
  heading-ink: "#222222"
  secondary-ink: "#333333"
  muted-ink: "#555555"
  control-border: "#B8B8B8"
  divider: "#D6D6D6"
  index-divider: "#C8C8C8"
  row-divider: "#E0E0E0"
typography:
  body:
    fontFamily: '"Noto Sans", "Sans"'
  micro:
    fontFamily: '"Noto Sans", "Sans"'
    fontSize: "10px"
  field-label:
    fontFamily: '"Noto Sans", "Sans"'
    fontSize: "10px"
    fontWeight: 700
  status:
    fontFamily: '"Noto Sans", "Sans"'
    fontSize: "11px"
  index-heading:
    fontFamily: '"Noto Sans", "Sans"'
    fontSize: "11px"
    fontWeight: 700
  section-title:
    fontFamily: '"Noto Sans", "Sans"'
    fontSize: "16px"
    fontWeight: 700
  page-title:
    fontFamily: '"Roboto Condensed", "Noto Sans", "Sans"'
    fontSize: "24px"
    fontWeight: 700
  checksum:
    fontFamily: '"Noto Sans Mono", "Monospace"'
    fontSize: "10px"
rounded:
  control: "2px"
components:
  button-primary:
    backgroundColor: "{colors.utility-red}"
    textColor: "{colors.paper}"
    rounded: "{rounded.control}"
    padding: "8px 12px"
  button-secondary:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    padding: "7px 10px"
  button-nav:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    padding: "8px 10px"
  button-nav-active:
    backgroundColor: "{colors.utility-red}"
    textColor: "{colors.paper}"
    rounded: "{rounded.control}"
    padding: "8px 10px"
  entry:
    backgroundColor: "{colors.paper}"
    rounded: "{rounded.control}"
    padding: "8px"
  release-index:
    backgroundColor: "{colors.paper}"
  release-row:
    backgroundColor: "{colors.paper}"
---

# Design System: gwtore Store

## Overview

**Creative North Star: "Japanese High-density Release Index"**

The Store is a native GTK 3 utility for scanning real package state, not a promotional storefront. Its white-and-ink surfaces, restrained utility red, gray dividers, compact sans typography, and close-set native controls make release identity and availability easy to compare.

**Observed in the finished GTK surface:** a persistent navigation rail, expanding browse work area, and details pane; a bordered release index that shrink-wraps its empty state and expands when populated; and a truthful empty-catalog state. The bundled variable Roboto Condensed face is registered with Fontconfig and used only for the page title. **Durable guidance:** keep package facts and actions legible, preserve GTK control behavior, and use red sparingly for selection, focus, primary actions, and state labels. Only the checksum uses a monospace face; package facts do not use a tabular-numeral feature.

**Key Characteristics:**
- Compact, information-led native desktop UI.
- White and gray planes, ink text, fine dividers, and utility red.
- Release identity, version, and install status remain grouped for scanning.
- Empty index content shrink-wraps; populated release rows reserve expansion for identity.
- GTK widgets and their native interaction model are the implementation, not a web or mobile component system.

## Colors

The observed palette is neutral and low-chroma, with utility red reserved for emphasis and selection.

### Primary
- **Utility Red** (`utility-red`): selected navigation, focus borders, and primary actions.
- **Utility Red Hover** (`utility-red-hover`): primary-action hover treatment.
- **State Red** (`state-red`): compact release-state labels.
- **Selection Wash** (`selection-wash`): pale selected-row surface behind dark text.

### Neutral
- **Window Gray** (`window-gray`): main window surface.
- **Sidebar Gray** (`sidebar-gray`): navigation rail surface.
- **Index Heading Gray** (`index-heading-gray`): release-index heading band.
- **Paper** (`paper`): details panel, controls, index, and list surfaces.
- **Row Hover Gray** (`row-hover-gray`) and **Control Hover Gray** (`control-hover-gray`): distinct hover surfaces for list rows and buttons.
- **Ink** (`ink`), **Heading Ink** (`heading-ink`), and **Secondary Ink** (`secondary-ink`): primary text and denser metadata.
- **Muted Ink** (`muted-ink`): supporting text and field labels.
- **Control Border** (`control-border`), **Divider** (`divider`), **Index Divider** (`index-divider`), and **Row Divider** (`row-divider`): control outlines, panel boundaries, and list separation.

**The Utility-Red Rule.** Red is an emphasis color, not a surface fill for ordinary content; retain it for the evidenced selected, focused, primary-action, and state-label treatments.

## Typography

**Page-title Font:** Roboto Condensed (bundled variable WOFF2 registered through Fontconfig; with Noto Sans and Sans fallbacks)

**Body Font:** Noto Sans (with Sans fallback)

**Checksum Font:** Noto Sans Mono (with Monospace fallback), used only for checksums.

**Character:** The condensed face distinguishes the page title while Noto Sans carries body text, controls, labels, and other headings. Noto Sans Mono is reserved for checksums. No tabular-numeral feature is specified.

### Hierarchy
- **Micro** (10px): compact supporting metadata and captions.
- **Field label** (10px, bold): metadata labels and form labels.
- **Status** (11px): operation status text.
- **Index heading** (11px, bold): the release-list header.
- **Section title** (16px, bold): secondary headings and empty-state title.
- **Page title** (24px, bold, Roboto Condensed): primary page heading only.
- **Checksum** (10px, monospace): selectable package SHA-256 value.

**The Role-Specific Type Rule.** Reserve Roboto Condensed for the page title, Noto Sans for body and controls, and Noto Sans Mono for checksums; do not infer tabular numerals from monospace.

## Layout

The GTK window is arranged as a horizontal three-part surface: a navigation rail, an expanding center work area, and a persistent details pane. At allocations of 1100px or more, the rail and details pane request 205px and 310px; below 1100px they request 170px and 250px. This is a GTK size-allocation adjustment.

Browse and submission pages use inset margins and compact box gaps. The browse work area places heading and status/count controls above search and filters. The bordered index shrink-wraps around its empty content; when rows exist, the index expands and its scrolled list reserves vertical space. Within each release row, the identity column expands while version and state metadata stays right-aligned. The current catalog is empty, so the empty-state copy and submission action are the rendered catalog content; do not suggest that packages are currently published.

**The Content-Fit Rule.** Let an empty catalog index fit its content; expand the bordered index and reserve row space when releases exist.

## Elevation & Depth

The stylesheet defines no custom drop shadows. Depth comes from the GTK layout, contrasting neutral surfaces, fine borders, and the release index's native inset frame. Preserve that frame treatment rather than adding decorative shadow layers.

## Shapes

Controls use the subtle shared corner treatment recorded as `rounded.control`. The details panel and release index are rectangular, border-defined regions; dividers are fine and functional rather than decorative. The GTK frame supplies an inset edge for the index.

## Components

These are native GTK 3 widgets styled with the Store stylesheet. Any HTML/CSS examples in the sidecar are render-only previews of their observed appearance, not application components or a web implementation.

### Buttons
- **Primary:** filled utility-red GTK button with white bold text; used for decisive actions such as submit and install.
- **Secondary:** white GTK button with a gray outline for refresh, preview, source, and other secondary actions.
- **Navigation:** transparent button at rest; the active item switches to a red fill with white text.
- **Hover / Focus:** buttons have a gray hover surface where defined; focus uses the red border treatment. The primary button retains its red fill on focus.

### Inputs / Fields
- **Style:** white GTK entries and combo boxes with a thin gray outline and the shared control corner.
- **Focus:** the border changes to utility red.
- **Use:** search and GitHub URL entry share the entry treatment; filters use a native combo box.

### Navigation
- **Style:** vertically grouped GTK buttons in the shaded rail. Selection is a red fill with white text; unselected controls are transparent with dark text.

### Release Index
- **Style:** a white GTK frame with a gray heading band and fine row separators. Its empty state shrink-wraps; the populated scrolled list expands and rows reserve room for identity beside right-aligned version/status metadata.
- **Rows:** selectable single-row items pair title/identifier with version/status metadata. Long checksums appear in the details panel, not the row. The selected row uses a pale-red surface and utility-red edge.

**The Native Controls Rule.** Extend the GTK widgets already used; do not document or introduce browser-only states, mobile navigation, or web component behavior as part of this system.

## Do's and Don'ts

### Do:
- **Do** keep actual release availability and install state explicit; preserve the truthful empty catalog presentation.
- **Do** use the extracted gray-and-ink palette and reserve utility red for the observed emphasis roles.
- **Do** keep release facts grouped and scannable in the index and details pane.
- **Do** retain GTK-native controls and selection behavior.

### Don't:
- **Don't** imply a game is published or available when the catalog contains no published entries.
- **Don't** replace the release index with promotional tiles that hide version or install state.
- **Don't** infer tabular numerals from the checksum's monospace face or add unimplemented motion and state treatments.
