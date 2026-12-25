# Terra Invicta campaign advisor

A mod DLL (`src/`, C# 6) writes what the player's faction can see to four files. An
MCP server (`server/`, Rust) answers questions from them. `contract/` holds the JSON
Schemas they share.

## Read these first

- `docs/DESIGN.md`: what this is and why.
- `docs/visibility.md`: what the game shows the player, and the condition on each field.
  The authority on what may be exported. Read it before touching any game read.
- `docs/decisions.md`: rulings, with who made them.

## Rules that must not break

- **Never leak hidden information.** Not in a field, a count, an error message or a
  log. If it is unclear whether the game shows something, leave it out.
- **The DLL only reads.** No input, sockets, processes, Harmony patches or random draws.
  `contract/game-api-allowlist.txt` lists every game member it may use. Adding a line
  means checking that member with `tools/writes.py` first.
- **Never write to the game folder, install into it or run the game** unless the owner asks
  for that specific action. Build output goes to `build/`.
- **Game objects are read on the main thread only.** The mod aims for 2 ms per frame. A step
  cannot be interrupted, so it can take longer: the log then names it.
- **The game must not crash.** Every mod loader callback has a catch-all.
- **Do not add a system reference to fix a DLL build error.** It compiles, then fails
  when the game loads it.

## Traps

- `FactionView` and `CouncilorView` return empty, `false` or `-1` for hidden values. Test
  the intel condition first. An empty result does not mean the real value is empty.
- A `null` field listed in `unknown` is hidden. A `null` field not listed means none.
- Loyalty without secrets is *apparent* loyalty. `turned` can be unknown even for the
  player's own councilors.
- Reading a fleet's name can write to the save. See "Reads that write" in
  `docs/visibility.md`.
- The mission screen's slider counts steps, not resources.
- The game parses every `.json` in a mod folder, so only `ModInfo.json` may be installed.

## Commands

Use the `justfile`. `just check` before every commit (`REFS=ref just check` without the game); `just --list` for the rest.

## Agents

- **An agent may do what it was asked to do, and nothing more.** One sent to review or
  research reports back. It does not commit, close tickets or push, even if the agent
  that sent it could.
- Whoever spawns an agent is accountable for it, and restates the rules above that apply.
- Commit to a local branch, and only when asked. Never push, or add a remote, unless the owner asks.

## Style

- Comments explain why, and name the evidence: the game method, or the measurement. Do
  not restate what the line does.
- Test names say what property holds. Assertion messages say what a failure means.
- Say which claims were checked in the running game, and which come only from
  disassembly.
