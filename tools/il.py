"""Disassembles methods of the game's Assembly-CSharp.dll, and finds their callers.

    il.py dis Type.Method ...       prints every overload of each method
    il.py callers REGEX             prints each method that calls, or reads a field, matching REGEX

It only reads the file: nothing of the game is loaded or run. TI_ROOT names the game's folder. writes.py and
mem.py use this module.
"""
import os
import re
import sys

import dnfile
from dncil.cil.body import CilMethodBody
from dncil.cil.body.reader import CilMethodBodyReaderBase
from dncil.clr.token import StringToken, Token

GAME = os.environ.get("TI_ROOT") or "/mnt/c/Program Files (x86)/Steam/steamapps/common/Terra Invicta"
ASSEMBLY = os.path.join(GAME, "TerraInvicta_Data", "Managed", "Assembly-CSharp.dll")

# Numbers of the metadata tables, as the first byte of a token gives them.
TYPE_REF, TYPE_DEF, FIELD, METHOD_DEF, MEMBER_REF, METHOD_SPEC = 0x01, 0x02, 0x04, 0x06, 0x0A, 0x2B


class _Reader(CilMethodBodyReaderBase):
    """Reads the bytes of one method body."""

    def __init__(self, data, offset):
        self.data, self.offset = data, offset

    def read(self, n):
        start = self.offset
        self.offset += n
        return self.data[start:self.offset]

    def tell(self):
        return self.offset

    def seek(self, offset):
        self.offset = offset
        return offset


class Assembly:
    """The types, methods and fields of an assembly. Rows are numbered from 1, as in tokens."""

    def __init__(self, path=ASSEMBLY):
        self.pe = dnfile.dnPE(path)
        self.tables = self.pe.net.mdtables
        self.type_of_method, self.type_of_field = {}, {}  # Row -> bare name of the type.
        for t in self.tables.TypeDef.rows:
            for m in t.MethodList:
                self.type_of_method[m.row_index] = str(t.TypeName)
            for f in t.FieldList:
                self.type_of_field[f.row_index] = str(t.TypeName)

    def method_name(self, row):
        return "%s.%s" % (self.type_of_method.get(row, "?"), self.tables.MethodDef.rows[row - 1].Name)

    def field_name(self, row):
        return "%s.%s" % (self.type_of_field.get(row, "?"), self.tables.Field.rows[row - 1].Name)

    def name(self, operand):
        """What an instruction names: Type.Member, a type, or a quoted text. Anything else as it is."""
        if isinstance(operand, StringToken):
            return repr(str(self.pe.net.user_strings.get(operand.rid)))
        if not isinstance(operand, Token):
            return str(operand)
        table, row = operand.table, operand.rid
        try:
            if table == METHOD_DEF:
                return self.method_name(row)
            if table == FIELD:
                return self.field_name(row)
            if table == MEMBER_REF:
                member = self.tables.MemberRef.rows[row - 1]
                owner = member.Class.row
                # A generic type has no name of its own here, only the kind of its row: TypeSpecRow.
                return "%s.%s" % (getattr(owner, "TypeName", type(owner).__name__), member.Name)
            if table == TYPE_DEF:
                return str(self.tables.TypeDef.rows[row - 1].TypeName)
            if table == TYPE_REF:
                return str(self.tables.TypeRef.rows[row - 1].TypeName)
            if table == METHOD_SPEC:
                return self.name(self.generic_method(row)) + "<>"
        except Exception as e:
            sys.exit("no name for token %#x: %s" % (operand.value, e))
        return hex(operand.value)

    def generic_method(self, row):
        """The token of the method that a MethodSpec gives type arguments to."""
        method = self.tables.MethodSpec.rows[row - 1].Method
        table = METHOD_DEF if method.table.name == "MethodDef" else MEMBER_REF
        return Token(table << 24 | method.row_index)

    def body(self, row):
        """The instructions of a method. Empty only for one without a body, such as an abstract method."""
        method = self.tables.MethodDef.rows[row - 1]
        if not method.Rva:
            return []
        try:
            offset = self.pe.get_offset_from_rva(method.Rva)
            return list(CilMethodBody(_Reader(self.pe.__data__, offset)).instructions)
        except Exception as e:
            # Not an empty body: a scan would take the method for a harmless one.
            sys.exit("cannot decode %s: %r" % (self.method_name(row), e))


def short(name):
    """Type.Member of a name, which can be a line of the allowlist: Name.Space.Outer+Type.Member(Parameters).

    The game's types are known here by their bare names.
    """
    path, _, member = name.split("(")[0].rpartition(".")
    if path.endswith("."):  # Type..ctor
        path, member = path[:-1], "." + member
    return re.split(r"[.+]", path)[-1] + "." + member


def disassemble(assembly, names):
    for name in names:
        rows = [row for row in assembly.type_of_method if assembly.method_name(row) == short(name)]
        if not rows:
            sys.exit("no such method: " + name)
        for row in rows:
            print("==", name)
            for i in assembly.body(row):
                operand = "" if i.operand is None else assembly.name(i.operand)
                print("  %04x %-12s %s" % (i.offset, i.opcode.name, operand))


def callers(assembly, pattern):
    found = False
    for row in assembly.type_of_method:
        used = {assembly.name(i.operand) for i in assembly.body(row)
                if isinstance(i.operand, Token) and i.opcode.name in ("call", "callvirt", "ldftn", "ldfld")}
        for member in sorted(used):
            if re.search(pattern, member):
                found = True
                print(assembly.method_name(row), "->", member)
    if not found:
        sys.exit("nothing calls or reads: " + pattern)


def main(arguments):
    if len(arguments) >= 2 and arguments[0] == "dis":
        disassemble(Assembly(), arguments[1:])
    elif len(arguments) == 2 and arguments[0] == "callers":
        callers(Assembly(), arguments[1])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
