#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
iconset="target/app-icon/Crab.iconset"
mkdir -p "$iconset"

# Include both standard and Retina representations, retaining the transparent background.
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/icons/crab.png \
        --out "$iconset/icon_${size}x${size}.png" >/dev/null
    retina_size=$((size * 2))
    sips -z "$retina_size" "$retina_size" assets/icons/crab.png \
        --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done

iconutil -c icns "$iconset" -o target/app-icon/Crab.icns
printf 'Built %s\n' target/app-icon/Crab.icns
