#!/usr/bin/env bash
# Works out the next release version from Conventional Commits since the last
# vX.Y.Z tag, and writes release notes.
#
#   feat!: / fix!: / BREAKING CHANGE:  -> major (minor while on 0.x)
#   feat:                               -> minor
#   fix: / perf:                        -> patch
#   anything else                       -> no release
#
# With no tag yet, the first release uses the version in Cargo.toml.
#
# Set BUMP=patch|minor|major to override what the commits say (taken
# literally: major on 0.x gives 1.0.0). BUMP=auto or unset uses the commits.
#
# Outputs (appended to $GITHUB_OUTPUT when set, otherwise printed):
#   version=X.Y.Z   (empty when there is nothing to release)
#   tag=vX.Y.Z
# and writes the release notes to the file given as $1 (default: notes.md).
set -euo pipefail

notes_file=${1:-notes.md}
out=${GITHUB_OUTPUT:-/dev/stdout}

breaking_re='^[a-zA-Z]+(\([^)]*\))?!:|^BREAKING[ -]CHANGE:'
feat_re='^feat(\([^)]*\))?:'
fix_re='^(fix|perf)(\([^)]*\))?:'

last=$(git describe --tags --abbrev=0 --match 'v[0-9]*' 2>/dev/null || true)

if [ -z "$last" ]; then
    range=HEAD
    next=$(perl -ne 'if (/^version\s*=\s*"([^"]+)"/) { print $1; exit }' Cargo.toml)
    bump=initial
else
    range="$last..HEAD"
    IFS=. read -r major minor patch <<< "${last#v}"
    log=$(git log --format='%s%n%b' "$range")
    if grep -qE "$breaking_re" <<< "$log"; then
        bump=major
    elif grep -qE "$feat_re" <<< "$log"; then
        bump=minor
    elif grep -qE "$fix_re" <<< "$log"; then
        bump=patch
    else
        bump=none
    fi
    # Before 1.0, breaking changes bump the minor version.
    if [ "$bump" = major ] && [ "$major" = 0 ]; then
        bump=minor
    fi
    case ${BUMP:-auto} in
        auto) ;;
        patch | minor | major) bump=$BUMP ;;
        *) echo "BUMP must be auto, patch, minor or major (got '$BUMP')" >&2; exit 1 ;;
    esac
    case $bump in
        major) next="$((major + 1)).0.0" ;;
        minor) next="$major.$((minor + 1)).0" ;;
        patch) next="$major.$minor.$((patch + 1))" ;;
        none) next="" ;;
    esac
fi

if [ -n "$next" ] && git rev-parse -q --verify "refs/tags/v$next" > /dev/null; then
    echo "Tag v$next already exists; nothing to release." >&2
    next=""
fi

section() { # regex, heading
    local lines
    lines=$(git log --format='%s (%h)' "$range" | grep -E "$1" | sed -E 's/^[a-zA-Z]+(\([^)]*\))?!?: */- /' || true)
    if [ -n "$lines" ]; then
        printf '### %s\n\n%s\n\n' "$2" "$lines"
    fi
}

{
    if [ "$bump" = initial ]; then
        printf 'First release.\n\n'
    fi
    section "$breaking_re" "Breaking changes"
    section "$feat_re" "Features"
    section "$fix_re" "Fixes"
} > "$notes_file"
if [ ! -s "$notes_file" ]; then
    printf 'Maintenance release.\n' > "$notes_file"
fi

echo "Last tag: ${last:-none}; bump: $bump; next: ${next:-none}" >&2
{
    echo "version=$next"
    echo "tag=${next:+v$next}"
} >> "$out"
