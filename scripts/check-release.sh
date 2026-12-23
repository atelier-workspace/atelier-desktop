#!/usr/bin/env bash
#
# Checks that a release branch of the desktop app has everything its release
# needs (ADR 0111), and says at once everything that is missing:
#
#   1. the branch is `release/X.Y.Z`, and Cargo.toml has that version;
#   2. `core-version`, the core the app is built with, has the same X.Y:
#      Z belongs to each of them;
#   3. the release notes are written, no longer a draft (ADR 0050);
#   4. every commit of the branch is back in `proto`, on GitHub.
#
# GitHub runs it at each push on a release branch (`.github/workflows/ci.yml`),
# with `scripts/check.sh` for the code itself, then waits for the core to be
# released (`scripts/release-core.sh`).
# `scripts/test-check-release.sh` tests both.
#
# Usage, from anywhere in the repository, with `origin/proto` up to date
# (`git fetch`):
#
#   scripts/check-release.sh [branch]        # the current one by default

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

# Always run from the repository root, whatever the current directory.
cd "$(dirname "$0")/.."

branch="${1:-$(git branch --show-current)}"
if ! [[ "${branch}" =~ ^release/([0-9]+\.[0-9]+)\.[0-9]+$ ]]; then
    echo "error: '${branch}' isn't a release branch (release/X.Y.Z)." >&2
    exit 1
fi
version="${branch#release/}"
minor="${BASH_REMATCH[1]}"

missing=0
ok() { echo "ok: $1"; }
missing() {
    echo "missing: $1" >&2
    missing=$((missing + 1))
}

cargo_version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
if [[ "${cargo_version}" == "${version}" ]]; then
    ok "version ${version}"
else
    missing "Cargo.toml says ${cargo_version}, the branch ${version}."
fi

core_version="$(cat core-version 2> /dev/null || true)"
if [[ "${core_version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "${core_version%.*}" == "${minor}" ]]; then
    ok "core ${core_version}"
else
    missing "core-version says ${core_version:-nothing}, not a core ${minor}.Z."
fi

if notes_problem="$(python3 scripts/release-notes.py check "${version}" 2>&1)"; then
    ok "release notes"
else
    missing "the release notes: ${notes_problem}"
fi

left_out="$(git rev-list --count refs/remotes/origin/proto..HEAD)"
if [[ "${left_out}" == 0 ]]; then
    ok "every commit is back in proto"
else
    missing "${left_out} commit(s) in 'origin/proto': merge '${branch}' into 'proto' and push it."
fi

if ((missing > 0)); then
    echo "${version} isn't ready: ${missing} thing(s) missing." >&2
    exit 1
fi
echo "${version} is ready."
