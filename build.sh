#!/usr/bin/env bash
# Compiles src/**/*.cs into build/TerraInvictaAdvisor.dll.
#
# The mod is compiled with -nostdlib -noconfig against the game's own
# assemblies, because a type reference bound to the wrong assembly only fails
# when the game loads the DLL. Never add a system reference to fix an error.
#
# Unity Mod Manager 0.34.2 is unpacked into .deps/umm/ from
#   https://github.com/newman55/unity-mod-manager/releases/download/0.34.2/UnityModManagerInstaller.zip
#   SHA-256 b3e2c50a4a5e242b00d34cbc447eb1a715a815cd015d7757e670c51e54aa0f15
#
# Usage: build.sh [--references]   the option only prints the assemblies it would compile against
#
# Environment:
#   REFS     REFS=ref builds without the game, against the stand-ins in ref/. The DLL is
#            the same to the byte (just check-refs).
#   TI_ROOT  game folder (read only)
#   UMM_DIR  folder holding UnityModManager.dll, at any depth. Defaults to
#            .deps/umm in this checkout, then in the main checkout.
set -euo pipefail

fail() {
    local code=$1
    shift
    printf 'build.sh: %s\n' "$@" >&2
    exit "$code"
}

root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ti=${TI_ROOT:-/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta}
managed=$ti/TerraInvicta_Data/Managed
out=$root/build/TerraInvictaAdvisor.dll

# Before any check can fail: a failed build must not leave an older DLL behind.
[[ ${1:-} == --references ]] || rm -f "$out"

# .NET SDK: csc.dll is run through dotnet.
command -v dotnet >/dev/null 2>&1 ||
    fail 3 "dotnet is not on PATH" "Fix: install the .NET SDK (package dotnet-sdk)."
# The one that global.json names: its compiler decides the bytes of the DLL.
version=$(cd "$root" && dotnet --version) ||
    fail 3 "dotnet has not the SDK that global.json names, see its message above" "Fix: install that version."
sdk=$(dotnet --list-sdks | grep -F -m1 -- "$version [") || fail 3 "dotnet does not list its own SDK $version"
[[ $sdk =~ ^([^[:space:]]+)\ \[(.+)\]$ ]] || fail 3 "cannot read the place of the SDK: $sdk"
csc=${BASH_REMATCH[2]}/${BASH_REMATCH[1]}/Roslyn/bincore/csc.dll
[[ -f $csc ]] ||
    fail 3 "no compiler at $csc" "Fix: reinstall the .NET SDK (package dotnet-sdk)."

# Without -optimize+ the DLL is marked as not to be optimized (DebuggableAttribute), and Mono then inlines nothing in it.
compile() {
    dotnet "$csc" -nologo -target:library -nostdlib -noconfig -deterministic -optimize+ "$@"
}

refs=()

# From the installed game.
use_game() {
    # Game assemblies: only those the code needs. The compiler reports a missing one.
    [[ -f $managed/Assembly-CSharp.dll ]] ||
        fail 2 "no Terra Invicta install at $ti" "Fix: set TI_ROOT to the game folder, or REFS=ref to build without the game."
    local name dir common main dll umm_dirs found
    for name in mscorlib System System.Core netstandard Assembly-CSharp \
        Newtonsoft.Json Unity.TextMeshPro UnityEngine.CoreModule UnityEngine.IMGUIModule UnityEngine.UI UnityEngine.UIModule; do
        [[ -f $managed/$name.dll ]] ||
            fail 2 "missing game assembly $managed/$name.dll" "Fix: verify the game files in Steam, or set TI_ROOT."
        refs+=("-r:$managed/$name.dll")
    done

    # Unity Mod Manager. The release zip nests its files, so search for the DLL.
    if [[ -n ${UMM_DIR:-} ]]; then
        umm_dirs=("$UMM_DIR")
    else
        umm_dirs=("$root/.deps/umm")
        if common=$(cd "$root" && git rev-parse --git-common-dir 2>/dev/null); then
            main=$(cd "$root" && cd "$common/.." && pwd)
            umm_dirs+=("$main/.deps/umm")
        fi
    fi
    found=()
    for dir in "${umm_dirs[@]}"; do
        [[ -d $dir ]] || continue
        mapfile -t found < <(find -H "$dir" -type f -name UnityModManager.dll | sort)
        ((${#found[@]} == 0)) || break
    done
    ((${#found[@]} > 0)) ||
        fail 2 "no UnityModManager.dll under: ${umm_dirs[*]}" \
            "Fix: unpack UnityModManagerInstaller.zip (URL at the top of build.sh) into .deps/umm, or set UMM_DIR."
    for dll in "${found[@]:1}"; do
        cmp -s "${found[0]}" "$dll" ||
            fail 2 "different copies of UnityModManager.dll:" "${found[@]}" \
                "Fix: remove all but one, or point UMM_DIR at the folder of the one to use."
    done
    refs+=("-r:${found[0]}")
}

# From the folder $1, which is ref/: see ref/README.md.
use_stand_ins() {
    local dir=$1 made=$root/build/ref packages framework name
    [[ -f $dir/packages.csproj ]] || fail 2 "no packages.csproj in $dir" "Fix: set REFS=ref."
    # --locked-mode: fails unless each package has the hash in packages.lock.json.
    (cd "$root" && dotnet restore "$dir/packages.csproj" --locked-mode) >&2 ||
        fail 2 "the official assemblies could not be fetched"
    packages=$(cd "$root" && dotnet msbuild "$dir/packages.csproj" -getProperty:NuGetPackageRoot)
    framework=${packages%/}/microsoft.netframework.referenceassemblies.net472/1.0.3/build/.NETFramework/v4.7.2
    refs=("-r:$framework/mscorlib.dll" "-r:$framework/System.dll" "-r:$framework/System.Core.dll")
    rm -rf "$made"
    mkdir -p "$made"
    # Each after those that it uses.
    for name in UnityEngine.CoreModule UnityEngine.UIModule UnityEngine.IMGUIModule UnityEngine.UI \
        Unity.TextMeshPro UnityModManager Assembly-CSharp; do
        # 0108: a name that a base also has. 0649: a field that nothing sets.
        # 0660, 0661: == without Equals and GetHashCode.
        compile -nowarn:0108,0649,0660,0661 "-out:$made/$name.dll" "${refs[@]}" "$dir/$name.cs"
        refs+=("-r:$made/$name.dll")
    done
    refs+=("-r:${packages%/}/newtonsoft.json/13.0.2/lib/net45/Newtonsoft.Json.dll")
}

if [[ -n ${REFS:-} ]]; then
    dir=$(cd "$root" && cd "$REFS" 2>/dev/null && pwd) || fail 2 "no folder $REFS in $root" "Fix: set REFS=ref."
    use_stand_ins "$dir"
else
    use_game
fi

# For tools/refs.sh.
if [[ ${1:-} == --references ]]; then
    printf '%s\n' "${refs[@]#-r:}"
    exit
fi

mapfile -t sources < <(find "$root/src" -type f -name '*.cs' | LC_ALL=C sort)
((${#sources[@]} > 0)) || fail 2 "no .cs files under $root/src"

mkdir -p "$root/build"
# -warnaserror: type conflicts and version mismatches are only warnings to the
# compiler, but they break loading in the game.
compile -langversion:6 -warn:4 -warnaserror+ "-out:$out" "${refs[@]}" "${sources[@]}"
printf 'Built %s\n' "$out"
