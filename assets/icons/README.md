# Crab app icon

`crab.png` is the source artwork, generated and edited with the built-in image
generation tool. The red crab has a transparent background, including the spaces
between its claws and legs; there is no background tile.

Run `bash build/mac/icon.sh` on macOS to resize the source into standard and Retina
representations and produce `target/app-icon/Crab.icns`. The macOS bundle script
does this automatically and installs the icon in `Crab.app/Contents/Resources`.

The bundle declares the icon through Apple's
[CFBundleIconFile](https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html)
key. Image conversion uses the macOS `sips` and `iconutil` tools.

## Original generation prompt

Use case: logo-brand. Asset type: production macOS app icon for a code editor named
Crab. Create one square 1024 by 1024 app icon: a bold, charming red crab centered on
a dark charcoal rounded-square tile. The crab has a simple confident silhouette,
broad bright vermilion shell, two large raised claws, a few clean short legs, and
two tiny dark eyes. Polished restrained macOS icon design, subtly dimensional with
soft highlights, crisp smooth edges, readable at 16px and 32px, generous breathing
room. Straight-on symmetric composition; no perspective mockup. The rounded-square
tile occupies about 88 percent of the canvas width and height, with transparent
corners and margins outside the tile. No text, letters, code symbols, logos, border,
watermark, extra objects or surrounding scene. The deliverable is the icon artwork
itself.

Generation option: transparent background enabled. The generated source is kept
at its original resolution; packaging resizes it to the required icon sizes.

## Background removal edit prompt

Use case: background-extraction. Asset type: existing Crab desktop app icon,
transparent PNG. Edit target: the provided assets/icons/crab.png. Remove only the
entire dark charcoal rounded-square tile and its background shadows, leaving
genuine alpha transparency everywhere outside the red crab, including gaps between
claws and legs. Preserve the existing red crab's exact silhouette, pose, eyes,
color, highlights, dimensional shading, centered placement, scale, and square
canvas. Clean antialiased edges; no dark halo, no new tile, no ground shadow, no
text, no added objects. Keep the crab artwork unchanged as closely as possible.

Edit tool: built-in image generation, transparent background enabled. The selected
output is saved as `assets/icons/crab.png`.
