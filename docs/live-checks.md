# Checks in the game

> The maintainer's checklist for the running game, with room for results. Players do not need it.

Earlier versions have run in a campaign. Version 0.1.0, the first release, has only been tested outside the game. After installing it,
do the first checks. The full checks below them take an evening. None of those has a recorded result yet,
except full check 8.

**Stop and uninstall** means: close the game without saving, follow
[Remove everything](building.md#remove-everything), and then [Restore your saves](building.md#restore-your-saves). Write down what happened first,
and keep a copy of both logs (full check 1).

## First checks after installing

Items 1 to 5 take about ten minutes, and the most important come first. Stop at the first one that fails. Before installing, back up your saves as in
[building.md](building.md#install), and save the campaign as `advisor-test`, **outside a mission phase**. Set the variables
from "Before you start" and paste the function `compare` from full check 2, and `hidden` from full check 3.

1. **The campaign is unchanged** (4 minutes). Start the game. At the main menu, turn the mod **off** (Ctrl+F10).
   Load `advisor-test` and stay paused. Save as `quick-off`. Turn the mod **on**, wait 1 minute, save as
   `quick-on`. Do not open another screen in between. Before you save it, the mod's settings must show a
   "Last write" from this minute: if not, the mod read nothing and this check proves nothing. Then:

   ```sh
   compare quick-off quick-on
   ```

   - [ ] No difference about the campaign (money, councilors, nations, missions, names of fleets): ____

2. **It works, without errors** (1 minute). The mod's settings show the version that you installed and "Last error: none". Ask the
   assistant, restarted since the server was rebuilt: "Which errors does the snapshot have?" None, above all no "left out".
   `snapshot.dat` must have that `mod_version` too: another one is still the file of the old mod.
   - [ ] Errors: ____
3. **Hidden things stay hidden** (1 minute), before you unpause:

   ```sh
   hidden quick-on
   ```

   - [ ] `ok` for councilors, habs and fleets: ____ (here the line for `odds.dat` can say NOT CHECKED)
4. **No stutter** (1 minute). Let time run and move the map. There is no hitch about every 5 seconds.
   - [ ] ____
5. **The new numbers** (3 minutes). Ask for each and compare with the screen:
   - [ ] Luna: is it surveyed, and what does the probe or the first base cost? (Intel screen) ____
   - [ ] The prices of two orgs in your market: ____
   - [ ] Investment points of one nation of yours, and the priorities of one control point: ____
   - [ ] The last three lines of the mission log: ____
   - [ ] The last three events, against the summary panel: ____
   - [ ] A paused project and its progress, against the list from which you pick a project: ____
   - [ ] A rival's free mission control, while paused and **before** you open that rival's Intel panel: ____

## As you play

6. **The open screen and notes** (4 minutes; all of it is in full check 9):
   - [ ] Paused, click a hab, then a nation. Each time ask "What am I looking at?": the answer follows. ____
   - [ ] Click an enemy councilor that you cannot identify and ask again. They stay "Unknown": ____
   - [ ] Let one game day pass. A rival's Boost income is the one on its Intel panel: ____
   - [ ] One nation of yours: the rest value in the unrest tooltip, and one price of Direct Investment: ____
   - [ ] Ask the assistant to note a goal. Restart the assistant. It still knows the goal: ____
7. **Nations and prices** (6 minutes). Ask for each and compare with the screen:
   - [ ] A nation in a federation: its own and its shared Boost and funding, on the nation panel: ____
   - [ ] The federation's members and leader, in the tooltip on the same panel: ____
   - [ ] A nation of yours in a federation, executive included: what blocks it from leaving. To compare,
         open another member of the federation and hover over your nation in its list of allies: ____
   - [ ] One nation's points gathered for a priority, and the range in its Boost row. The row is per year and the
         answer per month: ____
   - [ ] The same nation's limit in the funding tooltip (per month, as a whole number), and its navies: ____
   - [ ] Two open objectives, with the techs still needed. The answer has no story text: ____
   - [ ] The price of an outpost at two sites of Luna, then at two sites of Mars if it is surveyed. If you can pay,
         compare with the list of targets, then cancel, do not confirm: ____
   - [ ] An abduction or xenoforming that your news feed shows is among the events: ____
8. **The log and trades** (as you play; the first box right after loading):
   - [ ] `log.dat` is there, and its `session` is that of `snapshot.dat`. Load an older save: a minute later no entry is
         later than that save's date: ____
   - [ ] Its newest lines are in the game's log panel or news feed with the same words. Except for
         a `trade`, which the mod words itself, none is about something that neither shows. A `choice` line can be missing from the news list on the screen until the game builds that
         list again, so look once more after the next news: ____
   - [ ] An event asks for a choice. Before you choose, `choice` in `screen.dat` has the window's question, each button, and the text of
         each tooltip. A button that you cannot press has `available` false: ____
   - [ ] After you choose, `choice` is gone and the result is in `log.dat`: ____
   - [ ] A mission whose slider ends because you lack the resource has one chance with `above_stock` in `odds.dat`. Get one more
         step's worth, and the slider shows the same chance: ____
   - [ ] Contact another faction and put things on both sides of the table. Within 2 seconds `trade` in `screen.dat` has the same
         things, amounts, answer and attitude. Minimize the window, or close it, and `trade` is gone from the file: ____
   - [ ] With the trade window open, ask whether they would accept. `trade_value` gives its `estimate` before the window does. Then
         ask what you can get for your side alone, and change that amount until the window's answer turns: it turns between `likely`
         and `at_best`. Note the stocks and amounts if it does not: ____
   - [ ] Close that window **without** a trade. `log.dat` has no entry of kind `trade`: ____
   - [ ] Make a trade in which you give more than half of your stock of a resource, and an org if you can. `log.dat` has it with `completed` true and exactly what changed hands, and `payments` has its
         resources with the reason `trade`: ____
   - [ ] The newest `payments` match what you just bought, with the right sign. None has the daily income: ____
   - [ ] `treaties` of each faction in `snapshot.dat` are those that the Intel screen shows with you: ____
   - [ ] No new stutter, also during a bombardment and while the trade window is open: ____
9. **Free sites and orgs** (10 minutes):
   - [ ] Intel screen, tab "Prospecting", faction filter "No Faction Presence". For one body, the sites are exactly those with
         `free` true in `snapshot.dat`. Without the filter, the others of that body have `free` false: ____
   - [ ] A site of a body that is not surveyed has no `free`, and lists it in `unknown`: ____
   - [ ] A site that is taken by a base that you do not know: `free` is false, and `base` and `base_owner` are null: ____
   - [ ] A rival's councilor whose orgs you can see: each is in `other_orgs` with the tier, incomes and bonuses of its
         tooltip. A councilor whose orgs you cannot see has none there: ____
   - [ ] Open the targets of Hostile Takeover, then cancel. The orgs without a councilor in the lists of all your
         councilors together are those in `pool_orgs`. If the list
         has none of a faction and its `pool_orgs` is in `unknown`, that is right too: ____
   - [ ] Contact another faction. Within some seconds `trade.offers` in `screen.dat` has the orgs, habs and projects of both
         lists, and only those. Fold the orgs with their tab: they stay. Fold the resources: `resources` is null: ____
   - [ ] In the same window, compare two orgs with their tooltips. If Pegasus Extraction, Orpheus Group or Polyanthus Financial Group
         is there, keep a copy of `screen.dat`: the reason why it was refused is not known: ____
   - [ ] Put one resource of theirs on the table. `limits` has the most that the window lets you ask for: ____
   - [ ] Time runs without a stutter just after that window opens, and while it stays open: ____
   - [ ] In the same window ask "which of their orgs can I get for one of mine?" Offer one swap that is called likely and one that
         is not named. What the window says to each: ____
   - [ ] Close the window without a trade and ask "who has an org with Administration?" The orgs are named with today's date, and
         the factions that you have not seen are named too: ____
   - [ ] Load a save from before that trade window and ask again: those orgs are gone from the answer: ____
10. **Timing and offers** (2 minutes):
   - [ ] Close a trade window. Within some seconds `Log.txt` of Unity Mod Manager (for its place see the `grep` in the full checks) has one line "Longest
         step since the last such line, in ms:". `frame` is all that the mod did in one frame, and the others are its parts.
         `odds` is the time of the odds sweep in one frame, not of one step.
         The first line after a start includes slow first calls, so note the second too: ____
   - [ ] When another faction makes an offer, `trade.their_offer` in `screen.dat` is true. Change an amount and change it
         back: it is false. In a window that you open yourself it is false: ____
   - [ ] In a mission phase, move an officer to another ship. The targets and chances for seizing a hab or fleet are worked out
         again: `odds.dat` has a new time: ____
11. **Slow steps** (2 minutes):
   - [ ] `Log.txt` can have lines "Steps longer than 2 ms since the last such line", never two within five minutes while
         the mod stays on. Such a line names parts of the mod and times, nothing of the campaign: ____
   - [ ] Trade an org, close the window and load a save at once. "Last write" in the mod's settings moves on again
         within a minute: ____
12. **Learning from the trade window** (5 minutes, in one trade window):
   - [ ] Put a deal on the table that is called borderline, and leave it for two seconds. Ask for a similar deal: `learned` says
         that one answer more was used. Ask for the same deal: `window_said` has the answer of the window: ____
   - [ ] Change an amount until the window's answer turns. The turning point is within about a tenth of what `trade_value`
         says after some answers. If it is not, keep a copy of `screen.dat`, `snapshot.dat` and `log.dat`: ____
   - [ ] The same with another faction than The Initiative: the middle was fitted to that one only: ____
   - [ ] Copy `screen.dat` just after the window opens, and again after you put a resource of theirs on the table. If
         `offers.theirs.resources` got smaller, the first was the whole stock: ____
13. **In the next mission phase**, as you play. The button changes from "Enemies are planning" to "Confirm
   Assignments" as usual, and one chance on the mission screen matches the assistant's.
   - [ ] ____

If check 1 or 3 fails, or the button in 13 stays at "Enemies are planning", **stop and uninstall**. If 4 fails, turn
the mod off. If in 6 an unidentified councilor has a name or a faction, turn the mod off: that is hidden information.
The same goes for a line in 8 that the game never showed you.
Anything else that is wrong in 5 to 12 is a bug, and no reason to uninstall.

## The full checks

The checks that could show harm come first. Do them in order, on a copy of a save.

### Before you start

- [ ] Run `python3 tools/trait_conditions.py`, with `TI_ROOT` set if the game is not in the usual folder. It must end with "Only known kinds of condition."
- [ ] Before you install anything, load your campaign and save it under a new name, `advisor-test`.
      Do this **outside a mission phase**. The mod-off checks need that.
      Then close the game and follow "Build and check" and "Install" in [building.md](building.md), the backup included.
- [ ] Use only `advisor-test` and saves made from it until checks 1 to 5 pass. The game goes on
      overwriting its autosaves, and the backup is what protects those.

Run the commands from the root of this repository, in one terminal in WSL2. They are for bash: if you
use another shell, such as fish, run `bash` first. In each new terminal, set these again:

```sh
WINUSER="<your Windows user>"
GAME="/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta"
DATA="/mnt/c/Users/$WINUSER/AppData/LocalLow/Pavonis Interactive/TerraInvicta/TerraInvictaAdvisor"
SAVES="<the Saves folder found in step 2 of Install in building.md>"
SERVER="$PWD/server/target/release/terra-invicta-advisor"
ls -d "$GAME" "$DATA/.." "$SAVES" "$SERVER"
```

The last command must print four paths and no error.

| Item | Value |
|---|---|
| Date | |
| Game version | |
| Commit of this repository (`git rev-parse --short HEAD`) | |
| Starting scenario | |
| Other mods installed | |

### 1. The mod loads, with no errors, and writes its files

The manager's window blocks clicks but does not pause the game, and it can open by itself. In every
check, pause the game before you open it, and close it before you unpause.

1. Start the game. Before loading a save, check that Terra Invicta Advisor is on in the manager's
   window (Ctrl+F10). Close the window.
2. Load `advisor-test`, pause the game, and leave it paused for 30 seconds. If the manager's window opens, close it.
3. Read the logs:

   ```sh
   grep -n -B2 -A8 'TerraInvictaAdvisor' "${GAME:?}/TerraInvicta_Data/Managed/UnityModManager/Log.txt"
   grep -n -B4 -A8 'TerraInvictaAdvisor' "${DATA:?}/../Player.log"
   ls -l "${DATA:?}"
   ```

Expected: the log says `Version '0.1.0'. Loading.` and `Active.` for the mod, with no error or
exception near its name. `snapshot.dat`, `screen.dat` and `log.dat` exist. Errors in the game's own log that do not name the mod are not
from this check.

- [ ] `snapshot.dat` appeared after ____ seconds. Mod errors in the logs: ____

`odds.dat` comes later. It needs a mission phase, with the mod on since before it began. Turning the mod on
during the phase also works, if it has already been on in this campaign since you loaded it. Check 2 gets there.

**Stop and uninstall if** the game crashes, hangs or does not start, or if the log has an error from the mod. The mod
writes each distinct error once for each start of the game, so one line can stand for many.

### 2. The campaign is unchanged

A save is a compressed text file. This compares two, prints how many lines differ, and then the first of them:

```sh
compare() {
    local a="${SAVES:?}/$1.gz" b="${SAVES:?}/$2.gz" out=/tmp/advisor-compare
    mkdir -p "$out"
    if ! zcat "$a" > "$out/a" || ! zcat "$b" > "$out/b" || [ ! -s "$out/a" ] || [ ! -s "$out/b" ]; then
        echo "$1 / $2: NOT COMPARED, a save is missing or cannot be read"
        return 1
    fi
    diff -a "$out/a" "$out/b" > "$out/diff"
    case $? in
        0) echo "$1 / $2: the same" ;;
        1) echo "$1 / $2: $(grep -a -c '^[<>]' "$out/diff") lines differ"; head -n 40 "$out/diff" ;;
        *) echo "$1 / $2: NOT COMPARED, diff failed"; return 1 ;;
    esac
}
```

"NOT COMPARED" is not a pass. If the game adds something to the name you type, use the name that
`ls "$SAVES"` shows, without `.gz`.

Some changes can happen only once, the first time the mod reads something. So the mod is off when
the campaign loads, and is turned on between two saves of the same session.

**Outside a mission phase:**

1. If the game is still open from check 1, quit it. Start it again. At the main menu, turn
   Terra Invicta Advisor **off** in the manager's window. Close the window, load `advisor-test`, pause at once if it is
   not paused, and stay paused. From here to step 4, **do not unpause and do not open any screen** except the
   manager's window and the save menu.
2. Save as `off-1`. Wait 3 minutes. Save as `off-2`. This shows what differs anyway.
3. Turn the mod **on**. Open its settings and wait until "Last write" shows the time now.
4. Wait 3 minutes more, in which the mod reads everything about 30 times. Save as `on-1`.

```sh
compare off-1 off-2
compare off-2 on-1
```

If "Last write" stays at "none yet", the game has planned missions since it started: `advisor-test` was made in a
mission phase before every faction had finished planning, or you played another save first. After 5 minutes the settings say "Paused. If this lasts,
restart the game to resume." It does no harm, but nothing was tested. Restart the game and begin again at step 1.

**In a mission phase,** in the same session, so that the mod has seen this campaign:

5. With the mod on, let time run until just before the next mission phase, and pause. Turn the mod **off**.
6. Let the phase begin. Assign nothing. While the other factions plan, the button on the mission screen says
   "Enemies are planning". Wait until it says **"Confirm Assignments"**, and do not click it. Save as
   `phase-1`. Wait 3 minutes. Save as `phase-2`.
7. Turn the mod **on**. Wait until `ls -l "$DATA"` shows a new time for `odds.dat`, and 1 minute more. Save as `phase-3`.

```sh
compare phase-1 phase-2
compare phase-2 phase-3
```

Stay in this phase for checks 3 and 4. Expected: each second pair differs only in the way that its
first pair does, which may be not at all.

| Pair | Lines that differ | What they are |
|---|---|---|
| off-1 / off-2 (mod off) | | |
| off-2 / on-1 (mod turned on) | | |
| phase-1 / phase-2 (mod off) | | |
| phase-2 / phase-3 (mod turned on) | | |

- [ ] `odds.dat` appeared ____ seconds after the mod was turned on in step 7
- [ ] If `odds.dat` did not appear, or the game did not let you save, write that down: ____

**Stop and uninstall if** a pair with the mod turned on differs in something its mod-off pair does not, and
the difference is about the campaign: money, a councilor, a nation, a mission, or a fleet's
`displayNameByFaction`. That last one is a known risk: the game stores a name for a fleet when
something asks for one.

One difference is allowed in phase-2 / phase-3: `missionControlUsage` of a faction that is not yours. The
odds make the game bring that number up to date, as picking a mission on the mission screen does. `compare`
does not say whose number it is. This does:

```sh
usage() {
python3 - "${SAVES:?}/$1.gz" "${SAVES:?}/$2.gz" <<'EOF'
import gzip, json, sys
def read(path):
    states = json.loads(gzip.open(path).read().decode("utf-8-sig"))["gamestates"]
    of = lambda kind: {s["Key"]["value"]: s["Value"] for s in states["PavonisInteractive.TerraInvicta." + kind]}
    player = next(p for p in of("TIPlayerState").values() if not p["isAI"])["faction"]["value"]
    return player, {i: f["missionControlUsage"] for i, f in of("TIFactionState").items()}
(player, before), (player_after, after) = map(read, sys.argv[1:])
if player != player_after or before.keys() != after.keys():
    sys.exit("NOT COMPARED: the saves are from different campaigns")
changed = {i for i in before if before[i] != after[i]}
print("yours:", "CHANGED" if player in changed else "the same", "- others that changed:", len(changed - {player}))
EOF
}
usage phase-2 phase-3
```

- [ ] Yours: ____ Others that changed: ____

"yours: CHANGED" is a real difference: stop and uninstall. An error or "NOT COMPARED" is not a pass.

What this cannot show:

- **The game's random number generator.** It is not in a save: the game starts a new one from the clock each
  time it loads. If the mod used up a random number, no save would show it.
- **Values that the game works out and keeps only in memory,** such as incomes and councilors' final attributes.
  For the odds, the mod can be the first to ask for some of them. The mission screen asks for the same ones
  when you pick a mission.
- **First reads before step 5.** In the phase, the mod has already read this campaign once.

The mod is written to use no random number and to cause no other lasting change. That was checked only in the
game's code.

### 3. Hidden things stay hidden

First, a comparison with the save, which knows everything. It prints numbers, not names:

```sh
hidden() {
python3 - "${SAVES:?}/$1.gz" "${DATA:?}" <<'EOF'
import gzip, json, os, sys
save, data = sys.argv[1:]
states = json.loads(gzip.open(save).read().decode("utf-8-sig"))["gamestates"]
def all_of(kind):
    return {s["Key"]["value"]: s["Value"] for s in states.get("PavonisInteractive.TerraInvicta." + kind, [])}
def load(name):
    try:
        with open(os.path.join(data, name), encoding="utf-8") as file:
            found = json.load(file)
    except (OSError, ValueError) as error:
        return print(name, "- NOT CHECKED:", error)
    if found["game_date"] != today:
        return print(name, "- NOT CHECKED: it is from", found["game_date"], "and the save from", today)
    return found
now = next(iter(all_of("TITimeState").values()))["currentDateTime"]
today = "%04d-%02d-%02d" % (now["year"], now["month"], now["day"])
player = next(p for p in all_of("TIPlayerState").values() if not p["isAI"])["faction"]["value"]
intel = {i["Key"]["value"]: i["Value"] for i in all_of("TIFactionState")[player]["intel"]}
hidden = {kind: {i for i, s in all_of(state).items() if s["exists"]
                 and (s["faction"] or {}).get("value") not in (None, player) and intel.get(i, 0) < 0.0999}
          for kind, state in [("councilors", "TICouncilorState"), ("habs", "TIHabState"), ("fleets", "TISpaceFleetState")]}
def report(what, ids, secret):
    shown = sorted(set(ids) & secret)
    print(what, "- nothing hidden to test with" if not secret else "- CHECK THESE: %s" % shown if shown else "- ok")
snapshot, odds = load("snapshot.dat"), load("odds.dat")
for kind in hidden if snapshot else []:
    report("snapshot.dat " + kind, [r["id"] for r in snapshot[kind]], hidden[kind])
def bases():
    # Numbers only: a name or a body here would tell you of a base that you have not found.
    habs, sites = all_of("TIHabState"), all_of("TIHabSiteState")
    taken = {(sites[at]["parentBody"]["value"], sites[at]["displayName"])
             for at in ((habs[i].get("habSite") or {}).get("value") for i in hidden["habs"]) if at in sites}
    wrong = 0
    for body in snapshot.get("space_bodies") or []:
        secret = [s for s in body["sites"] if body["survey"] == "done" and (body["id"], s["site"]) in taken]
        priced = any("outpost" in s for s in body["sites"] if s not in secret)
        for site in secret:
            told = site["base"] or site["base_owner"] or {"base", "base_owner"} & set(site["unknown"])
            wrong += bool(told or (priced and "outpost" not in site))
    print("snapshot.dat sites -", "WRONG: %d" % wrong if wrong else "ok, or no such case")
if snapshot:
    bases()
if odds and not odds["entries"]:
    print("odds.dat - NOT CHECKED: it has no odds")
elif odds:
    report("odds.dat targets", [e["target"]["id"] for e in odds["entries"]], set().union(*hidden.values()))
EOF
}
hidden phase-3
```

If you had to skip `phase-3`, use `hidden on-1` before you unpause. It can check only the snapshot.

- [ ] Snapshot: councilors ____ habs ____ fleets ____ Odds: targets ____ (expected: `ok` for each)
- [ ] Snapshot: sites ____ (`ok, or no such case`: one text for both, so that it does not tell whether such a base exists). After `WRONG`, do not look for the site: the file
      may tell you of a base that you have not found. Turn the mod off and report the number.
- [ ] "NOT CHECKED" is not a pass. Reason, if it says so: ____
- [ ] For each number after "CHECK THESE", find that record in the file and look for it in the game.
      Is it on any screen, or in the mission screen's list of targets? ____

Then compare with the screens. Ask the assistant for the councilors, habs and resources of two
factions: one you know little about, and one you know a lot about. Compare each value.

- [ ] A hab that you know exists but have not detected is absent: ____
- [ ] An enemy councilor whose place you do not know is absent: ____ (the Intel screen lists such
      councilors as "Unknown")

| | Low intel | High intel |
|---|---|---|
| Faction | | |
| Resources and projects: same as the screen, or unknown in both | | |
| Councilors: same people, same details, same unknowns | | |
| Habs and fleets: same list | | |
| Values that differ | | |

- [ ] Your own faction, councilors and one nation match their screens: ____
- [ ] `control_point_budget` matches the two control point numbers in the top bar, which rounds
      them: ____ `control_point_cost` of a nation matches the tooltip of its control points: ____
- [ ] Your own fleets have their names, not "Unknown": ____

**Stop and uninstall if** the advisor shows something that no screen shows you. A value that is
missing or wrong, but not secret, is a bug and no reason to uninstall.

### 4. Mission odds match the mission screen

In the same phase as `phase-3`. **Wait until the other factions have finished planning:** the button then
says "Confirm Assignments" instead of "Enemies are planning". Until the first write after that, `odds.dat` can still hold
odds from before, and say that they are complete. So wait until the file's time is later than that change.

```sh
stat -c 'written %y' "${DATA:?}/odds.dat"; date '+now     %F %T'; grep -o '"game_date":"[^"]*"' "$DATA/odds.dat"
```

- [ ] Odds written at ____ Their game date is today's date in the game: ____

First, count which missions have odds, to learn whether the mod leaves any out:

```sh
count_odds() {
python3 - "${DATA:?}/odds.dat" <<'EOF'
import json, sys
WATCH = ["Control Space Asset", "Assault Enemy Space Asset", "Sabotage Hab Module", "Hostile Takeover",
         "Steal Project", "Sabotage Project"]
odds = json.load(open(sys.argv[1], encoding="utf-8"))
have = {e["mission_name"] for e in odds["entries"]}
missing = {n["mission_name"] for n in odds["not_computed"]}
print("complete:", odds["complete"], " evaluations:", odds["evaluations"], "of", odds["cap"], " errors:", odds["errors"])
print("with odds:", len(have), sorted(have))
print("partly missing:", sorted(have & missing))
print("no odds at all:", len(missing - have), sorted(missing - have))
print("never worked out:", len({s["mission_name"] for s in odds["skipped_missions"]}))
for name in WATCH:
    print("  %s: %s" % (name, "has odds" if name in have else "no odds" if name in missing else "not offered, or no target you can pay for"))
EOF
}
count_odds
```

Expected: "errors" is `[]`, and "no odds at all" is 0, unless the evaluations reached the cap. The six at the end need other
factions' incomes: each says "has odds", or "not offered, or no target you can pay for". "Never worked out" counts
the missions that win the game, which never have odds. Run it in at least two later phases too.

| | After planning | Next phase | Phase after that |
|---|---|---|---|
| Missions with odds | | | |
| Missions with no odds at all, and which | | | |
| Evaluations, of the cap | | | |
| How many of the six say "no odds" | | | |

If `odds.dat` is not written although planning is over, the mod may be waiting for the game to refresh your
own totals. Assign a mission that costs something, and see if it is written within 15 seconds. If that does
not help, finish the phase and wait for the next day in the game: ____

Then compare. Choose missions that `count_odds` lists under "with odds", with one of the six if you can.

1. Open the mission screen for one of your councilors. Choose a mission and target, and **do not
   confirm**. Watch the spend slider for 30 seconds without touching it.
2. Ask the assistant for the odds of that mission against that target. Check the date and age in its answer.
   A target that you have not identified is "Unknown" with a place in brackets. It is the place that the
   game's list of targets shows for it.
3. Set the slider to zero, to a middle amount that the answer lists, and to its end. Compare.

Do this for several missions, with at least one contested mission and one that always succeeds.

| Councilor, mission, target | Zero: screen / advisor | Partial | Full | Largest spend: screen / advisor |
|---|---|---|---|---|
| (contested) | | | | |
| (contested) | | | | |
| (contested) | | | | |
| (automatic) | | | | |

- [ ] The slider did not move on its own: ____

**Stop and uninstall if** the slider moves on its own, or a mission is chosen, changed or confirmed
without you. Wrong odds are a bug: write them down, and do not rely on odds until it is fixed.

### 5. The other factions' planning goes on as normal

The other factions plan at the start of a phase, while you assign your missions. The button on the mission
screen says "Enemies are planning" and cannot be clicked. When they have finished, it says "Confirm Assignments".

1. With the mod on, before a phase begins, start this:

   ```sh
   while sleep 1; do echo "$(date +%T)  $(stat -c '%y' "${DATA:?}/snapshot.dat" | cut -c12-19)"; done
   ```

2. Let the phase begin. Time it from its start until the button says "Confirm Assignments".
3. The second time that the loop prints stands still while they plan, then move on. Planning can be
   shorter than the 5 seconds between writes, and then no gap shows. Press Ctrl+C to end it.
4. Confirm your missions and let the phase end. Turn the mod **off** before the next phase begins, and leave it
   off for that whole phase. Time the planning again. Turn the mod back on after the phase.
5. Do both once more, because planning takes longer in some phases than in others. Play through at least three
   phases with the mod on.

| Seconds from the start of the phase to "Confirm Assignments" | Mod on | Mod off |
|---|---|---|
| First time | | |
| Second time | | |

- [ ] Phases completed with the mod on: ____
- [ ] Longest gap between writes: ____ Did they start again after planning? ____

**Stop and uninstall if** the button stays at "Enemies are planning", both times with the mod on are much longer than both
with it off, a phase does not end after you confirm, or the game crashes in one. If only the files stop for good, look at the mod's settings: after 5 minutes they say
"Paused. If this lasts, restart the game to resume." That does no harm. Note when it happened: ____

### 6. Speed, and the size of the answers

Use your latest campaign, or load an old save with many habs and fleets. Show the frame rate with
Steam's overlay or another tool that you already use. Look at the same view, paused, for a minute with
the mod on and a minute with it off. The mod aims to use at most 2 ms of a frame, though one large item can
take longer.

| | Mod off | Mod on |
|---|---|---|
| Game date, number of known habs and fleets | | |
| Frames per second, paused | | |
| Frames per second, time running | | |
| Stutter every 5 seconds? | | |

Then measure the answers:

```sh
hello() {
    echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"0"}}}'
    echo '{"jsonrpc":"2.0","method":"notifications/initialized"}'
}
call() { echo '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"'$1'","arguments":{}}}'; }
server() { "${SERVER:?}" --data-dir "${DATA:?}" --game-dir "${GAME:?}"; }

ls -l "${DATA:?}"
for tool in campaign_summary get_research get_councilors get_habs get_resources; do
    reply=$( (hello; call $tool; sleep 2) | server | tail -n 1)
    case "$reply" in
        *'"isError":true'*) echo "$tool: ERROR, not a size: $reply" ;;
        *'"structuredContent"'*) echo "$tool: $(printf %s "$reply" | wc -c) bytes" ;;
        *) echo "$tool: NO ANSWER" ;;
    esac
done
```

An answer holds its data twice, once as text and once as structured data. Claude Code may cut off or
refuse a very long one: ask it for each of these too.

| File or answer | Bytes | Did the assistant get all of it? |
|---|---|---|
| `snapshot.dat` | | |
| `odds.dat` | | |
| campaign_summary | | |
| get_research | | |
| get_councilors | | |
| get_habs | | |
| get_resources | | |

**Uninstall, or keep the mod off, if** the game stutters visibly with it on and not with it off. This
does not harm the campaign.

### 7. The files can be read while the game writes them

**The time changes on every write**, even if nothing else does. With the campaign paused:

```sh
for i in $(seq 30); do echo "$(date +%T)  $(stat -c '%y' "${DATA:?}/snapshot.dat" | cut -c12-19)"; sleep 1; done
```

- [ ] The second time moves on about every 5 seconds: ____

**The server reads cleanly meanwhile.** Let time run in the game. With the functions from check 6 this
asks 2,000 times in about 2 minutes:

```sh
(hello; for i in $(seq 2000); do call campaign_summary; sleep 0.05; done; sleep 2) | server > /tmp/replies.txt
echo "answers: $(grep -c structuredContent /tmp/replies.txt), errors: $(grep -c '"isError":true' /tmp/replies.txt)"
grep '"isError":true' /tmp/replies.txt | head -n 3
```

- [ ] Answers: ____ of 2000. Errors: ____ What they say: ____
- [ ] "Last error" in the mod's settings: ____

No result here is a reason to uninstall: only these files are involved.

- **If reads fail or mix two versions, or the mod keeps failing to replace a file,** a fallback has to be built: a small
  second file with a hash of the data file, moved into place after each write. The server would read both, and try again if
  they do not match.
- **If only the time does not change,** look at `TouchIfSame` in `src/Core/SnapshotWriter.cs`, which sets it when the
  content is the same.

### 8. The game's trait data

```sh
python3 tools/trait_conditions.py
```

The mod relies on none of the game's trait conditions drawing a random number. The 8 kinds in use were
checked, and this fails if there is another. One condition in the game's data has no type. It
is always true and draws nothing.

- [x] 2026-12-21, game version 1.0.65: only known kinds.
- [ ] After each game update, and after installing a mod that changes traits: ____

**Keep the mod off if** it reports an unchecked kind, until that kind has been checked.

### 9. Each tool against its screen

Compare each with the game's screen. A difference is a bug, not a reason to uninstall.

- [ ] **Nation screen**, for one nation of yours and one of another faction: investment points per month,
      and for each control point the weights of the priorities. Priorities that the screen does not list
      are not in `get_nation` either: ____
- [ ] **Mission screen**: move the slider through every step. Each amount has a chance in
      `evaluate_mission`, and those marked `worked_out` are at most 1% off: ____
- [ ] **Mission log**, opened with its button: `search_log` with `kind` "mission" has the same lines in the same
      order, and nothing that the log lacks: ____
- [ ] After loading a save, `search_log` still has the lines, with each `report` that it had before: ____
- [ ] **Research screen**: the points of each faction for the three global techs, and your weights and
      percentages for all slots: ____
- [ ] **Space bodies**: the output ranges of a site without a survey, and the exact values after one. A site with
      the hazard symbol is `irradiated`. The Boost for a mine at Luna (`mine_boost`) matches the tooltip on the
      Intel screen: ____
- [ ] **Launch costs**: the lunar probe, and the first base and station at Luna and in Earth orbit, against the
      panel's minimum cost from Earth. A first base that you cannot pay for has a cost, but no place or
      days. The same with less than 2 free mission control: ____
- [ ] A site with a base that you know of is taken. One whose base you do not know of has only `free` false: ____
- [ ] **Orgs**: an org that one of your councilors cannot take does not list them in `can_take`: ____
- [ ] **XP**: for one councilor, the rows of the "Spend XP" panel with their prices: ____
- [ ] **Dates**: when a disabled and a defended control point end, against the tooltip. The arrival of one fleet,
      against its panel: ____
- [ ] **Time per frame** with a body that has many orbits and sites, such as Jupiter's moons, late in a campaign.
      One body is one step that the mod cannot split, so it can take longer than 2 ms: ____

- [ ] **Mission control of another faction**, with the game paused: note it from `get_resources`, then open
      that faction's panel on the Intel screen. Both numbers are the same: ____

- [ ] **Incomes of another faction**: let a day pass after loading, then compare `get_resources` with the
      amounts per month on that faction's panel. Research is lower by its bonus. Right after loading they
      are `(?)`, or `monthly_income_not_ready` with `include` "rivals", never 0: ____

- [ ] **Modules under construction**: one of yours and one of a rival, against the tooltip in the plan of the
      hab. The date is the same. If an alien hab has one, it has no date: ____

- [ ] **`session_start_date`** in `snapshot.dat` is the date of the save you loaded, and stays so as time runs. Turn the
      mod off and on: it and `session` stay the same. Turn the mod off, load another save, turn it on: if the
      mod writes at all, the field is not there: ____

- [ ] **`campaign_id`** in `snapshot.dat` stays the same after you load another save of the campaign, and
      differs in another campaign: ____

- [ ] **Project slots**: `get_research` has the same open, closed and empty slots as the research screen.
      Replace a project that has progress: it is then `paused` with the same progress as in the list from
      which you pick: ____

- [ ] **Events**: each line of `search_log` that is not `assigned`, `seen`, `trade`, `payment` or a note is in the news feed or in a list of the summary panel, with the same
      date. None names a faction that the game's own line does not name: ____

- [ ] **Unrest tooltip** of a nation with unrest: its rest value and change per month are `unrest_rest_value` and
      `unrest_change_month`: ____
- [ ] **Direct Investment panel**, in a nation where you hold a control point: the same priorities and prices for one point
      as in `get_nation`, limit minus used is `direct_investment_left`, and a priority with `can_buy` 0 cannot be
      raised: ____
- [ ] **Open screen** (`get_open_screen`), paused. Open each main screen and its tabs, and select in turn a nation,
      a hab and a module, one of your councilors, one of another faction, a fleet, a project to choose and an
      org. Each is named within about 2 seconds: ____
- [ ] Click a nation on the map and open each tab of its panel: `tab` follows. Then open the **nations screen** and the
      council: `detail_panel` is null in both. Back on the map it is that nation again, if its panel is: ____
- [ ] In the nations screen, click a row. Write down whether it opens a list of control points: ____
- [ ] Close each panel. What was selected in it is gone from the answer: ____
- [ ] An **enemy councilor that you cannot identify** is "Unknown", at most with a place. Read `screen.dat`: it has no
      `id` and no faction for them: ____
- [ ] In the mission phase, choose a mission, then a target, then move the slider, without confirming. The answer
      follows each step. Then confirm it: it moves to `assigned_missions`. Also start from a click on a
      target, and change the target: ____
- [ ] With another window in front of the game, `stat -c %y "$DATA/screen.dat"` still changes. If not, the
      game stands still in the background and the answer says how old it is: ____
- [ ] **Notes** (`notes`): add a goal, then restart the assistant and the game. It is still there. Load a save from
      before the date of the goal: it is not shown, and `campaign_summary` says that 1 note was set aside. After
      `dismiss_set_aside` it no longer says so: ____

### Result

- [ ] All passed. Use the mod in the real campaign from: ____
- Faults found: ____
