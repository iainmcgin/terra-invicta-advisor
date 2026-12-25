#!/usr/bin/env bash
# Writes the stand-ins in ref/, or checks them. Both need the installed game.
#
#   tools/refs.sh           writes ref/*.cs anew from what the mod uses
#   tools/refs.sh --check   fails unless ref/*.cs are what it would write, and the DLL
#                           built against them is the one built against the game
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"
unset REFS
made=build/ref-check
dll=build/TerraInvictaAdvisor.dll
rm -rf "$made"
mkdir -p "$made"

./build.sh
cp "$dll" "$made/game.dll"
references=$(./build.sh --references)
mapfile -t references <<<"$references"
dotnet run --project tools/refs -- "$made/game.dll" src "$made" "${references[@]}"

if [[ ${1:-} != --check ]]; then
    rm -f ref/*.cs
    cp "$made"/*.cs ref/
    exit
fi

for file in "$made"/*.cs ref/*.cs; do
    diff -u "ref/${file##*/}" "$made/${file##*/}" || {
        echo "refs.sh: ref/ is out of date. Fix: just refs" >&2
        exit 1
    }
done
REFS=ref ./build.sh
cmp "$dll" "$made/game.dll" || {
    echo "refs.sh: the DLL built against ref/ is not the one built against the game" >&2
    exit 1
}
sha256sum "$dll"
