#!/usr/bin/env bash
#
# Builds and runs the app like `cargo run`, but on macOS signs it first with
# a stable local code-signing identity.
#
# Why: `cargo build` gives the app a new signature at every rebuild, and the
# macOS Keychain remembers "Always Allow" for one signature only, so it asks
# for the Mac's password again (twice) after each rebuild. Signed with the
# same certificate every time, the app keeps its permission.
#
# The certificate is, in order:
#
#   1. the one named by ATELIER_SIGNING_IDENTITY, if it is set;
#   2. an "Apple Development" one, which Xcode makes for whoever builds the
#      iPad app;
#   3. none: the app runs unsigned, and the Keychain keeps asking. Create one
#      in Keychain Access (Certificate Assistant > Create a Certificate, type
#      "Code Signing"), then name it in ~/.zshrc:
#
#        export ATELIER_SIGNING_IDENTITY="<the certificate's name>"
#
# The Keychain still asks once per key the first time the app is signed with a
# certificate: "Always Allow" then holds after every rebuild.
#
# Usage, from anywhere in the repository:
#
#   scripts/run.sh [--release] [app arguments…]
#   scripts/run.sh --workspace /tmp/demo --insecure-dev-keys

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

profile="debug"
if [[ "${1:-}" == "--release" ]]; then
    profile="release"
    shift
    cargo build --release
else
    cargo build
fi
app="target/${profile}/atelier"

if [[ "$(uname)" == "Darwin" ]]; then
    identity="${ATELIER_SIGNING_IDENTITY:-}"
    if [[ -z "${identity}" ]]; then
        # By its fingerprint: a name can stand for two certificates. Sorted,
        # so that every build takes the same one.
        identity="$(security find-identity -v -p codesigning |
            awk '/"Apple Development/ { print $2 }' | sort | head -n 1)"
    fi
    if [[ -z "${identity}" ]]; then
        echo "note: no code-signing certificate, so the app is not signed:" \
            "macOS will ask for the keychain again after each rebuild" \
            "(see the top of scripts/run.sh)." >&2
    else
        # --force replaces the signature the linker gave the app. The
        # identifier is fixed: the linker's changes with the build.
        codesign --force --sign "${identity}" \
            --identifier com.atelier-brainhelper.atelier.dev "${app}"
    fi
fi

exec "${app}" "$@"
