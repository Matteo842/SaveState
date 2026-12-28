#!/usr/bin/env bash
# Makes the Flatpak of SaveState from the program already built for Linux.
#
#   packaging/flatpak/build.sh <program> <version> <result.flatpak>
#
# Needs flatpak and flatpak-builder. The runtime comes from Flathub the first
# time (about 1.5 GB). See README.md in this folder.
set -euo pipefail

if [ $# != 3 ]; then
  sed -n '2,7s/^# \{0,1\}//p' "$0" >&2
  exit 2
fi
program=$(realpath "$1")
version=$2
result=$(realpath -m "$3")

id=io.github.Matteo842.SaveState
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cp "$here/$id.yml" "$here/$id.desktop" "$root/$id.png" "$root/LICENSE" "$work"
cp "$program" "$work/SaveState"
sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$(date +%F)/" \
  "$here/$id.metainfo.xml" > "$work/$id.metainfo.xml"

cd "$work"
flatpak remote-add --user --if-not-exists flathub "$flathub"
flatpak-builder --user --install-deps-from=flathub --disable-rofiles-fuse \
  --default-branch=stable --repo=repo build "$id.yml"
# --runtime-repo: where the computer of the user finds the runtime.
flatpak build-bundle --runtime-repo="$flathub" repo "$result" "$id" stable
ls -lh "$result"
