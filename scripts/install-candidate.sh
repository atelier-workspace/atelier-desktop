#!/usr/bin/env bash
#
# Builds a release candidate of Atelier and installs it on this computer, in
# place of the installed app (ADR 0043). Release candidates are never
# tagged or published: Alexandre uses each one every day during a freeze
# (ADR 0036), and when the official release comes out, the candidate updates
# itself to it through the normal updater (0.0.5-rc.2 < 0.0.5).
#
# What it does, in order:
#
#   1. Checks the version has a suffix (`0.0.5-rc.1`) and that Cargo.toml,
#      in the core and the desktop app, says its number (`0.0.5`): the
#      number is raised and committed once, when the freeze starts.
#   2. Checks the three repositories have nothing uncommitted, so the
#      candidate is exactly the commits it prints.
#   3. Builds the bundle with `ATELIER_CANDIDATE_VERSION` set: the app says
#      it is that version, uses the real data folder ("Atelier") and keeps
#      its updates on (`src/build_kind.rs`).
#   4. Signs it ad hoc, exactly like the release workflow:
#      `ATELIER_SIGNING_IDENTITY` is ignored, so the updater's team check
#      passes between the candidate and the official release.
#   5. Replaces the installed app, which must not be running: the old one
#      goes to the Bin (it can be put back), the new one takes its place.
#
# The first launch of each candidate asks once for the Mac's password to
# read the workspace key (a new ad hoc signature): choose "Always Allow".
#
# Usage, from anywhere in the repository:
#
#   scripts/install-candidate.sh [--dry-run] <version>                    # macOS
#   scripts/install-candidate.sh [--dry-run] <version> --app <Atelier.app>
#   scripts/install-candidate.sh [--dry-run] <version> --appimage <file>  # Linux
#
# On macOS the app replaced is /Applications/Atelier.app unless `--app`
# names another one. On Linux, `--appimage` names the AppImage to replace.
# `--dry-run` runs every check, then stops before building.

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

step() { printf '\n\033[1m==> %s\033[0m\n' "$1"; }
fail() {
    echo "error: $1" >&2
    exit 1
}

usage="usage: scripts/install-candidate.sh [--dry-run] <X.Y.Z-rc.N> [--app <Atelier.app> | --appimage <file>]"
dry_run=false
version=""
installed=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --dry-run) dry_run=true ;;
        --app | --appimage)
            [[ $# -ge 2 ]] || fail "$1 needs a path. ${usage}"
            installed="$2"
            shift
            ;;
        -*) fail "unknown option $1. ${usage}" ;;
        *) version="$1" ;;
    esac
    shift
done

[[ -n "${version}" ]] || fail "${usage}"
[[ "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+-[0-9A-Za-z.]+$ ]] ||
    fail "'${version}' is not a release candidate's version (expected X.Y.Z-rc.N, for example 0.0.5-rc.1). An official release goes through scripts/release.sh."
release_version="${version%%-*}" # 0.0.5-rc.1 -> 0.0.5

system="$(uname)"
case "${system}" in
    Darwin) installed="${installed:-/Applications/Atelier.app}" ;;
    Linux) [[ -n "${installed}" ]] || fail "on Linux, name the AppImage to replace with --appimage <file>." ;;
    *) fail "this script runs on macOS and Linux only." ;;
esac

core="$(cd .. && pwd)/atelier-core"
docs="$(cd .. && pwd)/atelier-docs"
desktop="$(pwd)"

step "Checking the versions"
for repository in "${core}" "${desktop}"; do
    cargo_version="$(sed -n 's/^version = "\(.*\)"/\1/p' "${repository}/Cargo.toml" | head -n 1)"
    [[ "${cargo_version}" == "${release_version}" ]] ||
        fail "$(basename "${repository}")/Cargo.toml says ${cargo_version}, but ${version} needs ${release_version} (raise it and commit, once per freeze)."
    echo "ok: $(basename "${repository}") ${cargo_version}"
done

step "Checking the repositories"
for repository in "${core}" "${docs}" "${desktop}"; do
    name="$(basename "${repository}")"
    [[ -d "${repository}/.git" ]] || fail "${repository} is not a git repository (clone the three repositories side by side)."
    [[ -z "$(git -C "${repository}" status --porcelain)" ]] ||
        fail "${name}: there are uncommitted changes (a candidate is built from commits only)."
    echo "ok: ${name} at $(git -C "${repository}" rev-parse --short HEAD) ($(git -C "${repository}" branch --show-current))"
done

step "Checking the installed app"
if [[ -e "${installed}" ]]; then
    echo "ok: ${installed} will be replaced"
else
    echo "note: ${installed} doesn't exist yet: the candidate is installed there."
fi
# The app being replaced must not run: it would keep its old files open,
# and its updater might install something over the candidate when it quits.
executable="${installed}"
[[ "${system}" == "Darwin" ]] && executable="${installed}/Contents/MacOS/atelier"
# Only a command line that starts with the executable: the path also
# appears in this script's own arguments (--appimage <file>).
running_pattern="^$(printf '%s' "${executable}" | sed 's/[][\.*^$+?(){}|/]/\\&/g')( |$)"
if pgrep -f "${running_pattern}" > /dev/null; then
    fail "Atelier is running from ${installed}: quit it first."
fi

if [[ "${dry_run}" == true ]]; then
    echo
    echo "Dry run: nothing was built or installed."
    exit 0
fi

step "Building Atelier ${version}"
# Only the candidate marker: never an official build, never a personal
# certificate (the candidate is signed ad hoc, like the release workflow).
build_environment=(env -u ATELIER_OFFICIAL_BUILD -u ATELIER_SIGNING_IDENTITY "ATELIER_CANDIDATE_VERSION=${version}")
if [[ "${system}" == "Darwin" ]]; then
    "${build_environment[@]}" scripts/bundle-macos.sh "${version}"
    built="target/bundle/Atelier.app"
    signature="$(codesign --display --verbose=2 "${built}" 2>&1)"
    grep -q "^Signature=adhoc" <<< "${signature}" || fail "the app isn't signed ad hoc."
    shown_version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "${built}/Contents/Info.plist")"
    [[ "${shown_version}" == "${version}" ]] || fail "the app says ${shown_version}, not ${version}."
else
    "${build_environment[@]}" scripts/bundle-linux.sh "${version}"
    built="$(ls target/bundle/Atelier-"${version}"-linux-*.AppImage)"
fi

step "Installing"
if [[ -e "${installed}" ]]; then
    if [[ "${system}" == "Darwin" ]]; then
        bin="${HOME}/.Trash/Atelier before ${version} $(date +%Y-%m-%d-%H%M%S).app"
        mv "${installed}" "${bin}"
        echo "The old app is in the Bin: ${bin}"
    elif command -v gio > /dev/null && gio trash "${installed}"; then
        echo "The old AppImage is in the Bin."
    else
        mv "${installed}" "${installed}.previous"
        echo "The old AppImage is kept as ${installed}.previous"
    fi
fi
if [[ "${system}" == "Darwin" ]]; then
    # ditto keeps the signature and the bundle's attributes.
    ditto "${built}" "${installed}"
else
    cp "${built}" "${installed}"
    chmod +x "${installed}"
fi

step "Installed Atelier ${version}"
for repository in "${core}" "${docs}" "${desktop}"; do
    echo "  $(basename "${repository}") $(git -C "${repository}" rev-parse --short HEAD)"
done
echo "It uses your real workspace and updates itself to ${release_version} when that comes out."
