#!/usr/bin/env bash
#
# Runs every check that must pass before a commit in atelier-desktop:
#
#   1. formatting   (cargo fmt)
#   2. lints        (cargo clippy, warnings are errors)
#   3. tests        (cargo test)
#   4. script tests (the checks of a release branch, the release script's
#                    golden workspace check, the release notes' format check)
#
# The core has its own checks in its repository (`../atelier-core/scripts/check.sh`).
#
# Usage, from anywhere in the repository:
#
#   scripts/check.sh

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

step() { printf '\n\033[1m==> %s\033[0m\n' "$1"; }

if [ ! -d ../atelier-core ]; then
    echo "error: ../atelier-core not found. Clone atelier-core next to this repository (see README)."
    exit 1
fi

step "Formatting"
cargo fmt --check

step "Lints"
cargo clippy --all-targets -- -D warnings

step "Tests"
cargo test

step "Script tests"
scripts/test-check-release.sh
scripts/test-check-golden-workspace.sh
python3 scripts/test-release-notes.py

step "All checks passed"
