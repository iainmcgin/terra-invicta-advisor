"""Lists the fields that a method of the game can write, by following its calls.

    writes.py Type.Method ...
    writes.py --wide [--without REGEX] Type.Method ...

Without --wide it follows calls by name: it merges overloads and skips overrides.

With --wide it follows the exact overload and every override of a virtual method. It also follows implementations
of the game's interfaces, methods of generic types, and iterators. It then also lists random draws and changes to
collections, with the calls that lead to them.

--without skips the methods that match, such as conditions that the installed data does not use. Where you cite the
result, say why it is right to leave them out.

A name can be a line of contract/game-api-allowlist.txt.

"Can" is meant in both: neither knows which branch runs, or which type an object really has. Neither follows a
call that comes back from a library, such as Equals from Dictionary.
"""
import argparse
import re
import sys

from dncil.clr.token import Token

from il import FIELD, MEMBER_REF, METHOD_DEF, METHOD_SPEC, Assembly, short

CALLS = ("call", "callvirt", "newobj")
STORES = ("stfld", "stsfld")
POINTERS = ("ldftn", "ldvirtftn")
VIRTUAL, NEW_SLOT = 0x40, 0x100
COLLECTION_CHANGES = re.compile(
    r"^(Add\w*|Clear|Dequeue|Enqueue|ExceptWith|Insert\w*|IntersectWith|Pop|Push|Remove\w*|Reverse|Sort|"
    r"SymmetricExceptWith|Try(Add|Remove|Update|Dequeue|Pop)|UnionWith|set_Item)$")


def compiler_made(name):
    """Fields of closures and iterators, which live no longer than the call."""
    return "c__" in name or "<>c" in name or ">d__" in name


def full_type_names(tables):
    outer = {n.NestedClass.row_index: n.EnclosingClass.row_index for n in tables.NestedClass.rows}

    def full(row):
        t = tables.TypeDef.rows[row - 1]
        if row in outer:
            return "%s+%s" % (full(outer[row]), t.TypeName)
        space = str(t.TypeNamespace or "")
        return "%s.%s" % (space, t.TypeName) if space else str(t.TypeName)

    return {full(row) for row in range(1, len(tables.TypeDef.rows) + 1)}


def writes_by_name(assembly, methods, root):
    """The methods reached from a name, and each field written with the first method seen to write it."""
    seen, waiting, writes = set(), [root], {}
    while waiting:
        method = waiting.pop()
        if method in seen:
            continue
        seen.add(method)
        for row in methods.get(method, []):
            for i in assembly.body(row):
                if not isinstance(i.operand, Token):
                    continue
                code, target = i.opcode.name, assembly.name(i.operand)
                if code in CALLS:
                    target = target.replace("<>", "")
                if code in STORES and ".ctor" not in method and not compiler_made(target):
                    writes.setdefault(target, method)
                elif (code in CALLS or code == "ldftn") and target in methods:
                    waiting.append(target)
    return seen, writes


class Wide:
    """Follows calls by row, so that each overload is itself, and to every method that could answer."""

    def __init__(self, assembly, without):
        self.assembly, self.tables, self.without = assembly, assembly.tables, without
        types = self.tables.TypeDef.rows
        self.owner, self.members = {}, {}  # Method row -> type row; type row -> (name, parameters) -> method rows.
        for t, row in enumerate(types, 1):
            named = self.members.setdefault(t, {})
            for m in row.MethodList:
                self.owner[m.row_index] = t
                named.setdefault(self.key(m.row), []).append(m.row_index)
        self.base, self.derived = {}, {}  # `derived` has the implementations of an interface too.
        links = [(t, row.Extends, True) for t, row in enumerate(types, 1)]
        links += [(i.Class.row_index, i.Interface, False) for i in self.tables.InterfaceImpl.rows]
        for t, parent, is_base in links:
            p = self.type_row(parent)
            if p:
                self.derived.setdefault(p, []).append(t)
                if is_base:
                    self.base[t] = p
        self.answers, self.bodies = {}, {}

    @staticmethod
    def key(method):
        blob = method.Signature
        blob = bytes(getattr(blob, "value", blob))
        at = 2 if blob[0] & 0x10 else 1  # A generic method first says how many type parameters it has.
        return str(method.Name), blob[at]

    def type_row(self, index):
        """The row in TypeDef of a base type, an interface or the owner of a member. None for a library's."""
        if index is None or not index.row_index:
            return None
        table = index.table.name
        if table == "TypeDef":
            return index.row_index
        if table != "TypeSpec":
            return None
        blob = index.row.Signature
        blob = bytes(getattr(blob, "value", blob))
        if blob[0] != 0x15:  # Not a generic type with its arguments.
            return None
        first = blob[2]
        size = 1 if first < 0x80 else 2 if first < 0xC0 else 4
        token = int.from_bytes(blob[2:2 + size], "big") & {1: 0x7F, 2: 0x3FFF, 4: 0x1FFFFFFF}[size]
        return token >> 2 if token & 3 == 0 else None

    def inherited(self, t, key):
        while t:
            if key in self.members[t]:
                return self.members[t][key]
            t = self.base.get(t)
        return []

    def overrides(self, row):
        """The method itself and all that can answer in its place."""
        if row in self.answers:
            return self.answers[row]
        found = [row]
        method = self.tables.MethodDef.rows[row - 1]
        if method.struct.Flags & VIRTUAL:
            key, top = self.key(method), self.owner[row]
            is_interface = self.tables.TypeDef.rows[top - 1].struct.Flags & 0x20
            waiting, seen = list(self.derived.get(top, [])), set()
            while waiting:
                t = waiting.pop()
                if t in seen:
                    continue
                seen.add(t)
                waiting += self.derived.get(t, [])
                if is_interface:
                    found += self.inherited(t, key)
                    # One that is implemented explicitly has the interface before its name.
                    found += [r for (name, count), rows in self.members[t].items() for r in rows
                              if count == key[1] and name.endswith("." + key[0])]
                else:
                    found += [r for r in self.members[t].get(key, [])
                              if not self.tables.MethodDef.rows[r - 1].struct.Flags & NEW_SLOT]
        self.answers[row] = found = sorted(set(found))
        return found

    def targets(self, token, is_virtual):
        """The methods of the game that a call can reach. Empty for a library's."""
        if token.table == METHOD_SPEC:
            token = self.assembly.generic_method(token.rid)
        rows = []
        if token.table == METHOD_DEF:
            rows = [token.rid]
        elif token.table == MEMBER_REF:
            member = self.tables.MemberRef.rows[token.rid - 1]
            rows = self.inherited(self.type_row(member.Class), self.key(member))
        if is_virtual:
            rows = [answer for row in rows for answer in self.overrides(row)]
        return rows

    def scan(self, row):
        """What one method does itself: fields written, draws, collections changed, and the methods it calls."""
        if row in self.bodies:
            return self.bodies[row]
        writes, draws, changes, calls = [], [], [], []
        in_constructor = str(self.tables.MethodDef.rows[row - 1].Name) == ".ctor"
        for i in self.assembly.body(row):
            if not isinstance(i.operand, Token):
                continue
            code, target = i.opcode.name, self.assembly.name(i.operand).replace("<>", "", 1) \
                if i.operand.table == METHOD_SPEC else self.assembly.name(i.operand)
            if code in STORES:
                if not in_constructor and not compiler_made(target):
                    writes.append(target)
            elif code in CALLS or code in POINTERS:
                rows = self.targets(i.operand, code in ("callvirt", "ldvirtftn"))
                calls += rows
                if code == "newobj" and rows and ">d__" in target:  # An iterator: its body is in MoveNext.
                    calls += self.members[self.owner[rows[0]]].get(("MoveNext", 0), [])
                if not rows:
                    if re.search("Random|Shuffle|NewGuid", target):  # Also helpers of the game's other assembly.
                        draws.append(target)
                    elif COLLECTION_CHANGES.match(target.rpartition(".")[2]):
                        changes.append(target)
        self.bodies[row] = writes, draws, changes, calls
        return self.bodies[row]

    def is_left_out(self, row):
        return self.without and re.search(self.without, self.assembly.method_name(row))

    def follow(self, method_rows):
        """The methods reached, each with the one that called it, and what they do, each with where."""
        answers = {answer for row in method_rows for answer in self.overrides(row) if not self.is_left_out(answer)}
        waiting = sorted(answers.union(method_rows))
        caller = {row: None for row in waiting}
        found = {}, {}, {}
        for row in waiting:  # Grows as it runs, so the first path found is a shortest one.
            *kinds, calls = self.scan(row)
            for seen, names in zip(found, kinds):
                for name in names:
                    seen.setdefault(name, []).append(row)
            for target in calls:
                if target not in caller and not self.is_left_out(target):
                    caller[target] = row
                    waiting.append(target)
        return caller, found

    def path(self, caller, row):
        steps = []
        while row:
            steps.append(self.assembly.method_name(row))
            row = caller[row]
        return " <- ".join(steps)


def main(arguments):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--wide", action="store_true")
    parser.add_argument("--without", metavar="REGEX")
    parser.add_argument("names", nargs="+", metavar="Type.Method")
    options = parser.parse_args(arguments)
    if options.without and not options.wide:
        parser.error("--without needs --wide")
    wide, names = options.wide, options.names
    assembly = Assembly()
    types = full_type_names(assembly.tables)
    fields = {assembly.field_name(row) for row in assembly.type_of_field}
    methods = {}
    for row in assembly.type_of_method:
        methods.setdefault(assembly.method_name(row), []).append(row)
    follower = Wide(assembly, options.without) if wide else None

    unknown = []
    for name in names:
        root = short(name)
        if name in types:
            print("==", name, "is a type")
        elif root not in methods:
            if root in fields:
                print("==", name, "is a field")
            else:
                unknown.append(name)
        elif wide:
            caller, (writes, draws, changes) = follower.follow(methods[root])
            print("==", name, "methods", len(caller), "fieldwrites", len(writes), "draws", len(draws), "changes", len(changes))
            for label, found in ("", writes), ("draws ", draws), ("changes ", changes):
                for target, rows in sorted(found.items()):
                    for row in rows if label else rows[:1]:
                        print("    %s%s <- %s" % (label, target, follower.path(caller, row)))
        elif not any(assembly.tables.MethodDef.rows[row - 1].Rva for row in methods[root]):
            print("==", name, "has no body: check its overrides")
        else:
            seen, writes = writes_by_name(assembly, methods, root)
            print("==", name, "methods", len(seen), "fieldwrites", len(writes))
            for field, method in sorted(writes.items()):
                print("   ", field, "<-", method)
    if unknown:
        sys.exit("no such member, nothing was checked: " + ", ".join(unknown))


if __name__ == "__main__":
    main(sys.argv[1:])
