#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

bump=${1:-}
case "$bump" in
  major | minor | patch) ;;
  *)
    echo "usage: $0 major|minor|patch" >&2
    exit 1
    ;;
esac

if [ -n "$(git status --porcelain)" ]; then
  echo "working tree is not clean" >&2
  exit 1
fi

branch=$(git rev-parse --abbrev-ref HEAD)
if [ "$branch" != "main" ]; then
  echo "not on main (on $branch)" >&2
  exit 1
fi

git fetch --quiet origin main --tags
if [ "$(git rev-parse HEAD)" != "$(git rev-parse origin/main)" ]; then
  echo "main is not in sync with origin/main" >&2
  exit 1
fi

current=$(sed -n 's/^version = "\([0-9]*\.[0-9]*\.[0-9]*\)"$/\1/p' Cargo.toml)
if [ -z "$current" ]; then
  echo "could not read version from Cargo.toml" >&2
  exit 1
fi

IFS=. read -r major minor patch <<<"$current"
case "$bump" in
  major)
    major=$((major + 1))
    minor=0
    patch=0
    ;;
  minor)
    minor=$((minor + 1))
    patch=0
    ;;
  patch)
    patch=$((patch + 1))
    ;;
esac
next="$major.$minor.$patch"
tag="v$next"

if git rev-parse --quiet --verify "refs/tags/$tag" >/dev/null; then
  echo "tag $tag already exists" >&2
  exit 1
fi

read -r -p "Release $current -> $next? [y/N] " answer
if [ "$answer" != "y" ]; then
  echo "aborted" >&2
  exit 1
fi

sed -i "s/^version = \"$current\"$/version = \"$next\"/" Cargo.toml
cargo update --workspace --quiet
git add Cargo.toml Cargo.lock
git commit --quiet -m "Release $tag"
git tag -a "$tag" -m "$tag"
git push --atomic origin main "$tag"

echo "Released $tag"
