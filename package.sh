#!/usr/bin/env bash
# Puts the two files that make up the mod into build/package/TerraInvictaAdvisor/.
# It installs nothing: copying that folder into the game's Mods/Enabled is up to the user.
#
# Exactly two files, because the game parses every .json in a mod folder.
set -euo pipefail

fail() {
    printf 'package.sh: %s\n' "$@" >&2
    exit 1
}

root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
dll=$root/build/TerraInvictaAdvisor.dll
package=$root/build/package/TerraInvictaAdvisor

# A link could lead out of build/, for example into the game folder.
for dir in "$root/build" "$root/build/package"; do
    [[ ! -L $dir ]] || fail "$dir is a link" "Fix: remove it."
done

# Before any check can fail: a failed run must not leave an older package behind.
rm -rf "$package"

[[ -f $dll ]] || fail "no DLL at $dll" "Fix: run ./build.sh first."
[[ -f $root/ModInfo.json ]] || fail "no ModInfo.json in $root" "Fix: restore it from git."
# Folders too: deleting or renaming a source changes only its folder.
newer=$(find "$root/src" "$root/ref" "$root/build.sh" "$root/global.json" \
    -path "$root/ref/obj" -prune -o -newer "$dll" -print -quit)
[[ -z $newer ]] || fail "$dll is older than $newer" "Fix: run ./build.sh first."

mkdir -p "$package"
cp "$root/ModInfo.json" "$dll" "$package/"
printf 'Packaged %s\n' "$package"
