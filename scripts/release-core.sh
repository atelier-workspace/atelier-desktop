#!/usr/bin/env bash
#
# Which core a release of the app is tested and built with (ADR 0111): the
# one named by `core-version`. GitHub's checks use it
# (`.github/workflows/ci.yml`); `scripts/test-check-release.sh` tests it.
#
# Usage, with the core's branches and tags fetched:
#
#   scripts/release-core.sh find <core folder> <core version>
#       Says the commit of that core: its tag once it is released, its
#       release branch until then.
#
#   scripts/release-core.sh released <core folder> <core version> <tree>
#       Passes once that core is released with the very content the checks
#       ran on: `<tree>`, the git tree of the commit they used. Merging
#       makes another commit, but keeps the content.

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

fail() {
    echo "error: $1" >&2
    exit 1
}

(($# >= 3)) || fail "usage: release-core.sh find|released <core folder> <core version> [tree]"
action="$1"
core="$2"
version="$3"
tag="refs/tags/v${version}"
branch="refs/remotes/origin/release/${version}"

case "${action}" in
    find)
        git -C "${core}" rev-parse --verify --quiet "${tag}^{commit}" ||
            git -C "${core}" rev-parse --verify --quiet "${branch}^{commit}" ||
            fail "the core has neither the tag v${version} nor the branch release/${version}."
        ;;
    released)
        (($# == 4)) || fail "the tree the checks ran on is missing."
        released_tree="$(git -C "${core}" rev-parse --verify --quiet "${tag}^{tree}")" ||
            fail "the core ${version} isn't released yet: merge its pull request, then run this job again."
        [[ "${released_tree}" == "$4" ]] ||
            fail "the core ${version} changed since these checks: choose 'Re-run all jobs'."
        echo "The core ${version} is released, as tested here."
        ;;
    *) fail "unknown action '${action}'." ;;
esac
