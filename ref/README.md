# Building without the game

The mod compiles against the game's assemblies, which must not be distributed. This folder
stands in for them where the game is not installed, such as in CI: `REFS=ref ./build.sh`.
The DLL is the same to the byte as the one built against the game. `just check-refs` shows
that, on a computer that has the game.

- `*.cs`: for the game, Unity, TextMesh Pro and Unity Mod Manager. `tools/refs` generates
  them, with only the types and members that the mod names, and without method bodies: every
  member throws. The assemblies made from them can be compiled against but not run, and are
  not a part of the package.
- `packages.csproj`: for the .NET Framework and Newtonsoft.Json, the official packages from
  NuGet (both MIT). `packages.lock.json` has their hashes.

When the mod uses a new member of the game, run `just refs`. Never edit the `.cs` files.

Run `just check-refs` before each release and after each game update. Nothing else notices
stand-ins that no longer match the game: CI builds against them without an error.
