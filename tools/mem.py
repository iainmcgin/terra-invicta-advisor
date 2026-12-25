"""Lists the members of a type of the game whose names match.

    mem.py Type:REGEX ...           REGEX ignores case; fields are marked (f)
"""
import re
import sys

from il import Assembly


def main(arguments):
    if not arguments or not all(":" in a for a in arguments):
        sys.exit(__doc__)
    types = Assembly().tables.TypeDef.rows
    for argument in arguments:
        name, pattern = argument.split(":", 1)
        found = [t for t in types if str(t.TypeName) == name]
        if not found:
            sys.exit("no such type: " + name)
        for t in found:
            members = {str(m.row.Name) for m in t.MethodList} | {"%s (f)" % f.row.Name for f in t.FieldList}
            print("==", name)
            print("  " + ", ".join(sorted(m for m in members if re.search(pattern, m, re.IGNORECASE) and "<" not in m)))


if __name__ == "__main__":
    main(sys.argv[1:])
