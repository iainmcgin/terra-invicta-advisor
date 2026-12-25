# Design

What this project is, and why it is built this way. [decisions.md](decisions.md) has the later rulings one by one, and
[visibility.md](visibility.md) the evidence for each field. Both contain spoilers; this page does not.

## Intent

An AI advisor to consult while playing Terra Invicta. It answers from the same information that the player has. It can only
look: it never acts in the game, and nothing outside can drive the game through it.

**Goals**

- Report only what the player's faction can see, by the game's own rules of visibility, and say what is not known.
- Never accept input in the game's process.
- Help the player to choose among many possible moves, and keep advice steady from one chat to the next.

**Not goals:** autopilot, testing of other mods, and protection against other programs of the same Windows user. Those could read
the files or put false data in them, but could not control the game with them.

**It has failed if** a file holds hidden information, even in a field that no tool shows; if the game stutters or its save changes;
or if an answer rests on old data and does not say so.

## Parts

```
Terra Invicta                                     your computer
+---------------------------+                     +-----------------------------+
| TerraInvictaAdvisor.dll   |  writes *.dat       | terra-invicta-advisor       |
| reads, filters, writes    | ------------------> | MCP server on stdio (Rust)  | <--> your agent
+---------------------------+                     +-----------------------------+
                                                     ^ the game's own data files (read)
                                                     v its own folder: history and notes (written)
```

| File | What it has | When it is written |
|---|---|---|
| `snapshot.dat` | what the player can see of the campaign | about every 5 seconds, over many frames |
| `odds.dat` | the chances of the player's own missions | in the mission phase |
| `screen.dat` | what the player has open | every second, in one frame |
| `log.dat` | the lines of the game's log and news for the player | after a change |

## Why files, and no connection

Three ways were considered:

1. **A socket in the game.** It can answer any question, but needs a listener, a token and a parser that must all be right.
2. **Files, and a file with requests.** The game would accept input again.
3. **Files only, the choice made here.** Nothing listens, so nothing can be attacked or driven. The price: new kinds of data need a new DLL and a
   restart of the game, and mission chances must be worked out ahead.

**JSON with JSON Schema, not protobuf.** `Google.Protobuf` needs `System.Memory`, which the game does not ship, and
`Newtonsoft.Json` is already there. Anyone can open the files and look for leaks. The schemas in `contract/` are the source of truth:
the Rust types are generated from them, and tests check the output of the C# types against them. Each file has a `format_version`.

## The mod (C# 6, `src/`)

- It is loaded by Unity Mod Manager. It has no Harmony patches, sockets or processes, and never draws a random number.
- **Main thread only.** The game's objects are read in small steps, with an aim of 2 ms per frame. One step can take longer. If the campaign
  changes during a pass, the pass is thrown away.
- **Writing** is done by a thread of its own: a temporary file, moved over the old one. If a reader holds the file, the next pass tries again.
- **Failures.** Every callback has a catch-all. What could not be read is left out and named in `errors`.
- **An allowlist.** `contract/game-api-allowlist.txt` has every member of the game that the DLL may use, with the reason. A test reads the
  built DLL and fails if it refers to anything else, or to sockets, HTTP, processes or Harmony.

## What the player can see

- The faction is always the player's. That cannot be configured.
- Where the game has a view of another faction or a councilor for its own screens, the mod reads that view. It also does for the
  player's own councilors, because their true loyalty can be hidden from the player.
- Everything else is exported only if a screen of the game shows it, and under the condition that the screen applies. If that is
  unclear, it is left out.
- A hidden field is `null` and named in `unknown`. Councilors, habs and fleets that the player cannot see are left out, and the file
  never says how many they are: the count is hidden information too.

## The server (Rust, `server/`)

- One program, on stdio. It reads the files again for every call. Each answer says how old the data is, and marks it when it is stale.
- **Its own folder** keeps what the files showed over time, the advisor's notes, strategy and decisions, and the answers seen in trade windows.
  It never writes into the folders of the game or the mod. After an older save is loaded, records of the abandoned future are set aside.
- **Calculators** use only what the player can see and the game's data files. What they do not count, they name. The game's code for the
  computer players is used for one thing, the pricing of trades, and there a hidden input is an assumption with a range.
- **Facts, not orders.** The tools give numbers and signs. The agent judges, and the player decides.
- **Spoilers.** Looking up a tech, project, module or mission shows it only if the game would show it to the player by now.

## Tests

`just check` runs them, except the few that read the installed game's files (`just check-game`). [live-checks.md](live-checks.md) is for what only the running game can show: that a save does not change,
that hidden things stay hidden, and that nothing stutters. On GitHub there is no game, so the DLL is built against the stand-ins in
[ref/](../ref/README.md). `just check-refs` proves that both builds give the same file.
