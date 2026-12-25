# Terra Invicta campaign advisor: task runner.

_default:
    @just --list

# Without the game and Unity Mod Manager, run `REFS=ref just check`: it builds the mod against the stand-ins in ref/.
# Format, lint, build and all tests. Run before committing.
check: check-parts check-join

[parallel]
[private]
check-parts: check-server check-mod

# Rust server: format, lint, tests.
check-server:
    cargo fmt --manifest-path server/Cargo.toml -- --check
    cargo clippy --manifest-path server/Cargo.toml --all-targets -- -D warnings
    cargo test --manifest-path server/Cargo.toml

# The server against the installed game's files, in TI_ROOT or Steam's usual folder. Only reads them.
check-game:
    cargo test --manifest-path server/Cargo.toml --lib -- --ignored

# Mod: build, package, then test both.
check-mod: package
    dotnet test tests/Advisor.Tests

# The two together: the mod's own code writes files, and the server loads them.
check-join:
    dotnet test tests/Advisor.Tests --filter FullyQualifiedName~EmitSample
    cargo test --manifest-path server/Cargo.toml --test contract -- --ignored csharp_output_loads

# With REFS=ref against the stand-ins in ref/. Never writes to the game folder.
# Build the mod DLL into build/, against the game's assemblies.
build:
    ./build.sh

# Build, then put the files to install into build/package/. Installs nothing.
package: build
    ./package.sh

# Write the stand-ins for the game's assemblies (ref/) anew. Needs the game.
refs:
    tools/refs.sh

# Check that ref/ is up to date and gives the same DLL as the game does. Needs the game.
check-refs:
    tools/refs.sh --check
