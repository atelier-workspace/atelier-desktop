#!/usr/bin/env bash
#
# Tests `scripts/check-release.sh` and `scripts/release-core.sh` on
# throwaway repositories that stand in for atelier-desktop and atelier-core,
# with their own "GitHub" (bare repositories beside them).
# `scripts/check.sh` runs it.
#
# Usage, from anywhere in the repository:
#
#   scripts/test-check-release.sh

# -e: stop on the first failing command. -u: error on undefined variables.
# -o pipefail: a pipeline fails if any command in it fails.
set -euo pipefail

cd "$(dirname "$0")/.."
real_scripts="$(pwd)/scripts"

sandbox="$(mktemp -d)"
trap 'rm -rf "${sandbox}"' EXIT
desktop="${sandbox}/atelier-desktop"
core="${sandbox}/atelier-core"
said="${sandbox}/said.txt"
failures=0

# A fixed author and no personal settings, so the test works the same on
# every machine (CI has no git identity).
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid

# new_repository <folder>: an empty one, with its "GitHub".
new_repository() {
    rm -rf "$1" "$1.git"
    git init --quiet --bare "$1.git"
    git init --quiet "$1"
    git -C "$1" remote add origin "$1.git"
    git -C "$1" checkout --quiet -b main
}

# commit <folder> <message>: commits everything on the current branch.
commit() {
    git -C "$1" add .
    git -C "$1" commit --quiet --allow-empty -m "$2"
}

# write_desktop <version> <core version>
write_desktop() {
    printf '[package]\nversion = "%s"\n' "$1" > "${desktop}/Cargo.toml"
    echo "$2" > "${desktop}/core-version"
    printf '# Atelier %s\n\n## Fixed\n\n- Something works again.\n' "$1" > "${desktop}/release-notes/$1.md"
}

# start_release <version> <core version>: everything it needs, on its
# branch and back in `proto`.
start_release() {
    new_repository "${desktop}"
    mkdir -p "${desktop}/scripts" "${desktop}/release-notes"
    cp "${real_scripts}/check-release.sh" "${real_scripts}/release-notes.py" "${desktop}/scripts/"
    git -C "${desktop}" checkout --quiet -b "release/$1"
    write_desktop "$1" "$2"
    commit "${desktop}" "$1"
    git -C "${desktop}" push --quiet origin HEAD:refs/heads/proto
}

# expect <ok|refused> <words the script must say> <test name> <command…>
expect() {
    local expected="$1" words="$2" name="$3" outcome=refused
    shift 3
    "$@" > "${said}" 2>&1 && outcome=ok
    if [[ "${outcome}" == "${expected}" ]] && grep -qF -- "${words}" "${said}"; then
        echo "ok: ${name}"
    else
        echo "FAILED: ${name} (${outcome})" >&2
        sed 's/^/    /' "${said}" >&2
        failures=$((failures + 1))
    fi
}

check=("${desktop}/scripts/check-release.sh")

start_release 0.2.0 0.2.0
expect ok "ready" "a release with everything passes" "${check[@]}"
expect refused "isn't a release branch" "another branch is no release" "${check[@]}" proto
expect refused "Cargo.toml says 0.2.0" "the version must be the branch's" "${check[@]}" release/0.3.0
expect refused "release notes" "everything missing is said at once" "${check[@]}" release/0.3.0
commit "${desktop}" "a fix"
expect refused "1 commit(s)" "a fix must be back in proto" "${check[@]}"

start_release 0.2.3 0.2.0
expect ok "ready" "a patch keeps an older core of the same X.Y" "${check[@]}"
start_release 0.3.0 0.2.4
expect refused "core-version says 0.2.4" "the core must have the app's X.Y" "${check[@]}"
rm "${desktop}/core-version"
expect refused "core-version" "core-version must exist" "${check[@]}"

# The core: 0.2.0 is released, 0.2.1 is still on its branch.
new_repository "${core}"
echo one > "${core}/code.txt"
commit "${core}" "0.2.0"
git -C "${core}" tag v0.2.0
git -C "${core}" checkout --quiet -b release/0.2.1
echo two > "${core}/code.txt"
commit "${core}" "0.2.1"
git -C "${core}" push --quiet origin main release/0.2.1 v0.2.0
git -C "${core}" checkout --quiet --detach v0.2.0

release_core=("${real_scripts}/release-core.sh")
commit_of() { git -C "${core}" rev-parse "$1^{commit}"; }
tree_of() { git -C "${core}" rev-parse "$1^{tree}"; }

expect ok "$(commit_of v0.2.0)" "a released core is taken at its tag" "${release_core[@]}" find "${core}" 0.2.0
expect ok "$(commit_of release/0.2.1)" "a core not released yet is taken on its branch" "${release_core[@]}" find "${core}" 0.2.1
expect refused "neither" "an unknown core is refused" "${release_core[@]}" find "${core}" 0.2.9

tested="$(tree_of release/0.2.1)"
expect refused "isn't released yet" "the app waits for its core" "${release_core[@]}" released "${core}" 0.2.1 "${tested}"
# Its pull request is merged: another commit, the same content.
git -C "${core}" checkout --quiet main
git -C "${core}" merge --quiet --no-ff -m "release" release/0.2.1
git -C "${core}" tag v0.2.1
expect ok "released" "a core merged as it was tested passes" "${release_core[@]}" released "${core}" 0.2.1 "${tested}"
expect refused "Re-run all jobs" "a core changed since the tests is refused" "${release_core[@]}" released "${core}" 0.2.1 "$(tree_of v0.2.0)"

if ((failures > 0)); then
    echo "${failures} release check test(s) failed" >&2
    exit 1
fi
echo "All release check tests passed"
