# IL tools

These scripts read the game's `Assembly-CSharp.dll` and print what its methods
do. They only read. They never write to the game folder and never load or run
the game's code. `docs/visibility.md` is based on their output.

## Setup

Run this from the repository root. It needs Python 3 and network access.

```sh
python3 -m venv .deps/il && .deps/il/bin/pip install dnfile dncil
```

The scripts look for the game in
`/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta`. If yours is
elsewhere, set `TI_ROOT` to the folder that contains `TerraInvicta_Data`.

## `il.py`: disassemble a method, or find its callers

```sh
.deps/il/bin/python tools/il.py dis TIFactionState.HasIntelOnCouncilorDetails
.deps/il/bin/python tools/il.py callers '^TIMissionTemplate\.GetValidTargets$'
```

`dis` takes one or more `Type.Method` names and prints every overload. A
property getter is `Type.get_Name`. A name that does not exist, or a method that
cannot be decoded, ends it with a message and exit code 1.
`callers` takes a regular expression and prints each method that calls, or
reads a field, matching it. With no match it says so and exits with 1. `writes.py` and `mem.py` import this file.

A call on a generic type prints as `TypeSpecRow.Method`, because the script does
not decode generic type names.

## `mem.py`: list a type's members

```sh
.deps/il/bin/python tools/mem.py 'TIFactionState:intel'
```

The part after the colon is a case-insensitive regular expression. Fields are
marked `(f)`. A type that does not exist ends it with exit code 1.

## `check_game_names.py`: check the mod's names after a game update

```sh
.deps/il/bin/python tools/check_game_names.py
```

It looks up every name in `contract/game-api-allowlist.txt`, and every private
name in `ApprovedReads` (`tests/Advisor.Tests/AssemblyRules.cs`), in the
installed game. It lists those that are missing and then exits with 1. A name
with parameter types must have the same ones.

A name that is still there can have changed what it does. After an update, also
check the reasons in the allowlist, and the order in `PlanMissions` that
`PrivateState.NothingPlannedYet` describes.

## `writes.py`: find the fields a method can write

```sh
.deps/il/bin/python tools/writes.py TISpaceFleetState.GetDisplayName
```

It follows calls and prints each field written, with the method that writes it.
The names can be lines of `contract/game-api-allowlist.txt`, with their namespace and
parameters. It says so when a name is a type or a field, or has no body because it is abstract. For
a name that does not exist, or a method on the way that cannot be decoded, it exits with 1.

Three things it does not do without `--wide`:

- It does not follow overrides of a virtual method.
- It does not report changes to a collection, such as `Dictionary.set_Item` or
  `List.Add`.
- It merges overloads, so it can report a write that the overload you call does
  not reach.

```sh
.deps/il/bin/python tools/writes.py --wide TISpaceFleetState.GetDisplayName
```

With `--wide` it does all three. It also follows interfaces, methods of generic types and
iterators, and lists random draws. Each line shows the calls that lead there. It takes every
override for possible, so most of what it lists for a method that asks conditions or
goals cannot happen. `--without REGEX` leaves out the methods that match. "How the random
numbers were checked" in `docs/visibility.md` has the pattern for the whole allowlist, and why each
part of it is right.

Neither way sees a call that comes back from a library, such as `Equals` from a `Dictionary`.

## `trait_conditions.py`: check the trait data after a game update

```sh
python3 tools/trait_conditions.py
```

It needs only Python. It counts the kinds of condition in `TITraitTemplate.json`, in the game
and in any installed mod, and fails if there is one besides the 8 that were checked. The mod
must not be used with an unchecked one: see "Random numbers" in `docs/visibility.md`.
