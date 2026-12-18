#!/usr/bin/env bash
#
# Builds the release app and packages it for macOS: `Atelier.app`, signed,
# inside a `.dmg` disk image (the file people download).
#
# Output, in `target/bundle/`:
#
#   Atelier.app
#   Atelier-<label>-macos-<arch>.dmg
#
# Signing:
#   - With `ATELIER_SIGNING_IDENTITY` set (see `run.sh`), the app is signed
#     with that certificate.
#   - Otherwise it gets an "ad-hoc" signature (`-`): free, but not notarized by
#     Apple, so a downloaded copy is refused at its first launch until it is
#     allowed in System Settings › Privacy & Security ("Open Anyway").
#
# The app icon is `assets/app-icon/icon-1024.png` (see the README there),
# turned into `AppIcon.icns`. Without it, the app gets macOS's default icon.
#
# Usage, from anywhere in the repository:
#
#   scripts/bundle-macos.sh [label]
#
# `label` only names the .dmg file (default: the app's version). The version
# inside the app comes from Cargo.toml, or from `ATELIER_CANDIDATE_VERSION`
# for a local release candidate (`scripts/install-candidate.sh`, ADR 0043):
# the same version the app says it is (`src/build_kind.rs`).

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

if [[ "$(uname)" != "Darwin" ]]; then
    echo "error: this script only runs on macOS." >&2
    exit 1
fi

step() { printf '\n\033[1m==> %s\033[0m\n' "$1"; }

# The first `version = "…"` line of Cargo.toml is the package's version.
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
version="${ATELIER_CANDIDATE_VERSION:-${version}}"
label="${1:-${version}}"
arch="$(uname -m)" # arm64 (Apple Silicon) or x86_64 (Intel)

bundle_dir="target/bundle"
app="${bundle_dir}/Atelier.app"
dmg="${bundle_dir}/Atelier-${label}-macos-${arch}.dmg"

step "Building the release binary"
cargo build --release

step "Assembling Atelier.app"
rm -rf "${bundle_dir}"
mkdir -p "${app}/Contents/MacOS" "${app}/Contents/Resources"
cp target/release/atelier "${app}/Contents/MacOS/atelier"

icon_png="assets/app-icon/icon-1024.png"
icon_plist_entry=""
if [[ -f "${icon_png}" ]]; then
    # An .icns holds the icon at several sizes: the Finder, the Dock and the
    # window switcher each pick the one they need (name@2x = Retina).
    iconset="${bundle_dir}/AppIcon.iconset"
    mkdir -p "${iconset}"
    for size in 16 32 128 256 512; do
        sips -z "${size}" "${size}" "${icon_png}" --out "${iconset}/icon_${size}x${size}.png" > /dev/null
        double=$((size * 2))
        sips -z "${double}" "${double}" "${icon_png}" --out "${iconset}/icon_${size}x${size}@2x.png" > /dev/null
    done
    iconutil --convert icns "${iconset}" --output "${app}/Contents/Resources/AppIcon.icns"
    rm -rf "${iconset}"
    icon_plist_entry="<key>CFBundleIconFile</key><string>AppIcon</string>"
else
    echo "note: ${icon_png} not found, the app gets the default icon." >&2
fi

# The app's identity card for macOS. The bundle identifier must stay the same
# across versions: macOS ties permissions to it.
cat > "${app}/Contents/Info.plist" << PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Atelier</string>
    <key>CFBundleDisplayName</key><string>Atelier</string>
    <key>CFBundleIdentifier</key><string>com.atelier-brainhelper.atelier</string>
    <key>CFBundleExecutable</key><string>atelier</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${version}</string>
    <key>CFBundleVersion</key><string>${version}</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <!-- Sync on the local network (ADR 0083 §9): why macOS asks, and the
         service the devices announce themselves under. -->
    <key>NSLocalNetworkUsageDescription</key><string>Atelier finds your workspace's other devices on this network to sync your pages with them.</string>
    <key>NSBonjourServices</key><array><string>_atelier-sync._udp</string></array>
    ${icon_plist_entry}
</dict>
</plist>
PLIST

step "Signing"
identity="${ATELIER_SIGNING_IDENTITY:--}"
if [[ "${identity}" == "-" ]]; then
    echo "note: ad-hoc signature (no ATELIER_SIGNING_IDENTITY): Gatekeeper will warn on the first launch." >&2
fi
codesign --force --deep --sign "${identity}" "${app}"
codesign --verify --deep --strict "${app}"

step "Creating the disk image"
# The window shows the app next to a shortcut to /Applications: drag, drop, done.
staging="${bundle_dir}/dmg-staging"
mkdir -p "${staging}"
cp -R "${app}" "${staging}/"
ln -s /Applications "${staging}/Applications"
# The volume's size is given rather than guessed: hdiutil's own guess from
# -srcfolder came out too small on GitHub's macOS runners ("create failed -
# No space left on device" with room left on the disk, v0.1.0). A fifth
# more than the app, plus a margin for the file system, is enough.
staging_megabytes="$(du -sm "${staging}" | cut -f1)"
volume_megabytes=$((staging_megabytes * 12 / 10 + 20))
hdiutil create -volname "Atelier" -srcfolder "${staging}" -size "${volume_megabytes}m" \
    -ov -format UDZO "${dmg}" > /dev/null
rm -rf "${staging}"

step "Done"
ls -lh "${dmg}"
