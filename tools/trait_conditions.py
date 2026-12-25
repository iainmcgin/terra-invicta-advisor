"""Counts the kinds of condition in the game's trait data, and fails on one nobody has checked.

The mod reads councilor attributes, and the game evaluates these conditions to do so. A condition
that values fleets would draw random numbers. See "Random numbers" in docs/visibility.md.
"""
import collections, glob, json, os, sys

GAME = os.environ.get("TI_ROOT") or "/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta"
# Checked in the game's code: none of these reaches a random draw.
KNOWN = {
    "TICouncilorCondition_bInHomeNation",
    "TIFactionCondition_efResourceValue",
    "TIGlobalCondition_bNuclearWeaponsUsed",
    "TINationCondition_fCohesion",
    "TINationCondition_fDemocracy",
    "TINationCondition_fEducation",
    "TINationCondition_fInequality",
    "TINationCondition_fUnrest",
    # The game's data has one without a type. It becomes the plain base class.
    "(no type)",
}


def kinds(value, key=""):
    """The type of every condition, and of anything else in the data that names a type."""
    if isinstance(value, dict):
        if "$type" in value:
            # "Namespace.Type, Assembly" is another way to write the same name.
            yield value["$type"].split(",")[0].split(".")[-1]
        elif "condition" in key.lower():
            yield "(no type)"
        for name, child in value.items():
            yield from kinds(child, name)
    elif isinstance(value, list):
        for child in value:
            yield from kinds(child, key)


base = os.path.join(GAME, "TerraInvicta_Data/StreamingAssets/Templates/TITraitTemplate.json")
# Another mod can change traits with a file of the same name.
mods = glob.glob(os.path.join(glob.escape(GAME), "Mods/Enabled/**/TITraitTemplate.json"), recursive=True)
new = set()
for path in [base, *mods]:
    with open(path, encoding="utf-8-sig") as file:
        traits = json.load(file)
    # The record named "dummy" only shows the format. The game's data has one in each file.
    counts = collections.Counter(k for t in traits if t.get("dataName") != "dummy" for k in kinds(t))
    print(path)
    for kind, count in sorted(counts.items()):
        print(f"{count:5}  {kind}{'' if kind in KNOWN else '   <-- NOT CHECKED'}")
    new |= counts.keys() - KNOWN
if new:
    sys.exit("Unchecked kinds of condition. Do not use the mod until each is shown to draw no random number.")
print("Only known kinds of condition.")
