"""Looks up every game name that the mod relies on in the installed game, and lists what is missing.

Run it after a game update. It only reads: contract/game-api-allowlist.txt, the ApprovedReads list in
tests/Advisor.Tests/AssemblyRules.cs, and the game's two assemblies.
"""
import os
import re
import sys

import dnfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GAME = os.environ.get("TI_ROOT") or "/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta"
SPACE = "PavonisInteractive.TerraInvicta."
PRIMITIVES = {
    0x01: "Void", 0x02: "Boolean", 0x03: "Char", 0x04: "SByte", 0x05: "Byte", 0x06: "Int16", 0x07: "UInt16",
    0x08: "Int32", 0x09: "UInt32", 0x0A: "Int64", 0x0B: "UInt64", 0x0C: "Single", 0x0D: "Double",
    0x0E: "String", 0x16: "TypedReference", 0x18: "IntPtr", 0x19: "UIntPtr", 0x1C: "Object",
}


class Signature:
    """The parameter types of a method, written as the allowlist writes them (TypeUse.ShortName)."""

    def __init__(self, tables, blob):
        self.tables, self.blob, self.at = tables, blob, 0

    def number(self):
        first = self.blob[self.at]
        size = 1 if first < 0x80 else 2 if first < 0xC0 else 4
        value = int.from_bytes(self.blob[self.at:self.at + size], "big")
        self.at += size
        return value & {1: 0x7F, 2: 0x3FFF, 4: 0x1FFFFFFF}[size]

    def named(self):
        token = self.number()
        table = (self.tables.TypeDef, self.tables.TypeRef, self.tables.TypeSpec)[token & 3]
        name = str(table.rows[(token >> 2) - 1].TypeName)
        # The allowlist keeps the outer class of a nested type: TIFactionState+GoalFilter.
        return (OUTER.get(token >> 2, "") if token & 3 == 0 else "") + name.split("`")[0]

    def type(self):
        kind = self.number()
        if kind in PRIMITIVES:
            return PRIMITIVES[kind]
        if kind in (0x11, 0x12):  # Value type, class.
            return self.named()
        if kind == 0x10:
            return self.type() + "&"
        if kind == 0x0F:
            return self.type() + "*"
        if kind == 0x1D:
            return self.type() + "[]"
        if kind == 0x13:
            return "!%d" % self.number()
        if kind == 0x1E:
            return "!!%d" % self.number()
        if kind == 0x15:  # Generic instance.
            name = self.type()
            return "%s<%s>" % (name, ", ".join([self.type() for _ in range(self.number())]))
        if kind == 0x14:  # Array with a shape.
            name = self.type() + "[]"
            self.number()
            for _ in range(2):
                for _ in range(self.number()):
                    self.number()
            return name
        if kind in (0x1F, 0x20):  # Modifier.
            self.number()
            return self.type()
        return "type 0x%02X" % kind

    def parameters(self):
        if self.number() & 0x10:
            self.number()
        count = self.number()
        self.type()
        return ", ".join([self.type() for _ in range(count)])


OUTER = {}  # Of the assembly being read: row of a nested type -> "Outer+".


def names_of(path):
    tables = dnfile.dnPE(path).net.mdtables
    OUTER.clear()
    nested = {n.NestedClass.row_index: n.EnclosingClass.row_index for n in tables.NestedClass.rows} if tables.NestedClass else {}
    rows = tables.TypeDef.rows

    def outer(row):
        return outer(nested[row]) + str(rows[nested[row] - 1].TypeName) + "+" if row in nested else ""

    for row in nested:
        OUTER[row] = outer(row)

    found = set()
    for row, t in enumerate(rows, 1):
        top = row
        while top in nested:
            top = nested[top]
        space = str(rows[top - 1].TypeNamespace or "")
        name = (space + "." if space else "") + outer(row) + str(t.TypeName)
        found.add(name)
        found.update("%s.%s" % (name, f.row.Name) for f in t.FieldList)
        for m in t.MethodList:
            full = "%s.%s" % (name, m.row.Name)
            blob = m.row.Signature
            found.add(full)
            found.add("%s(%s)" % (full, Signature(tables, bytes(getattr(blob, "value", blob))).parameters()))
    return found


def main():
    with open(os.path.join(ROOT, "contract", "game-api-allowlist.txt"), encoding="utf-8") as f:
        allowed = [line.split("#")[0].strip() for line in f if line.strip() and not line.startswith("#")]
    with open(os.path.join(ROOT, "tests", "Advisor.Tests", "AssemblyRules.cs"), encoding="utf-8") as f:
        private = [SPACE + name for name in re.findall(r'^\s*new\(GameSpace \+ "([^"]+)"', f.read(), re.M)]
    if not allowed or not private:
        sys.exit("Found no names to look up: has the format of the allowlist or of ApprovedReads changed?")

    managed = os.path.join(GAME, "TerraInvicta_Data", "Managed")
    found = set()
    for assembly in ("Assembly-CSharp.dll", "Assembly-CSharp-firstpass.dll"):
        found |= names_of(os.path.join(managed, assembly))

    missing = [("allowlist", n) for n in allowed if n not in found] + [("ApprovedReads", n) for n in private if n not in found]
    for source, name in missing:
        print("missing (%s): %s" % (source, name))
    print("%d allowlist names and %d private names looked up, %d missing" % (len(allowed), len(private), len(missing)))
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
