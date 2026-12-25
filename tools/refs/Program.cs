// Writes the stand-ins for the game's assemblies that a build without the game uses (ref/README.md):
//
//   refs <built mod DLL> <source folder> <output folder> <reference>...
//
// The references are the real assemblies that build.sh compiles against. The compiler binds the mod's sources to
// them, and only what the mod names is written: declarations, never a method body. The bodies are never read.
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

string[] official = ["mscorlib", "System", "System.Core", "netstandard", "Newtonsoft.Json"];

var references = args[3..].Select(path => MetadataReference.CreateFromFile(path)).ToArray();
var trees = Directory.EnumerateFiles(args[1], "*.cs", SearchOption.AllDirectories).Order(StringComparer.Ordinal)
    .Select(path => CSharpSyntaxTree.ParseText(File.ReadAllText(path), new CSharpParseOptions(LanguageVersion.CSharp6), path)).ToArray();
var compilation = CSharpCompilation.Create("mod", trees, references, new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
var errors = compilation.GetDiagnostics().Where(d => d.Severity == DiagnosticSeverity.Error).ToArray();
if (errors.Length > 0)
{
    Console.Error.WriteLine(string.Join("\n", errors.Take(10)));
    return 1;
}

var stubs = new Stubs(official, AccessorsIn(args[0]));
foreach (var tree in trees) stubs.AddUsesIn(tree.GetRoot(), compilation.GetSemanticModel(tree));
Directory.CreateDirectory(args[2]);
foreach (var (assembly, text) in stubs.Write())
{
    File.WriteAllText(Path.Combine(args[2], assembly + ".cs"), text);
}
Console.WriteLine($"{stubs.TypeCount} types, {stubs.MemberCount} members");
return 0;

// The accessors that the DLL calls, as "Type.get_Name". A symbol does not say which of the two is used.
static HashSet<string> AccessorsIn(string dll)
{
    using var file = new PEReader(File.OpenRead(dll));
    var reader = file.GetMetadataReader();
    var found = new HashSet<string>();
    foreach (var handle in reader.MemberReferences)
    {
        var member = reader.GetMemberReference(handle);
        var parent = member.Parent;
        if (parent.Kind == HandleKind.TypeSpecification) found.Add("?." + reader.GetString(member.Name));
        if (parent.Kind != HandleKind.TypeReference) continue;
        found.Add(reader.GetString(reader.GetTypeReference((TypeReferenceHandle)parent).Name) + "." + reader.GetString(member.Name));
    }
    return found;
}

internal sealed class Stubs(string[] official, HashSet<string> accessors)
{
    private static readonly SymbolDisplayFormat Names = SymbolDisplayFormat.FullyQualifiedFormat
        .WithGlobalNamespaceStyle(SymbolDisplayGlobalNamespaceStyle.Omitted);

    private readonly Dictionary<INamedTypeSymbol, HashSet<ISymbol>> types = new(SymbolEqualityComparer.Default);
    private readonly Dictionary<INamedTypeSymbol, HashSet<INamedTypeSymbol>> interfaces = new(SymbolEqualityComparer.Default);

    public int TypeCount => types.Count;

    public int MemberCount => types.Values.Sum(members => members.Count);

    public void AddUsesIn(SyntaxNode root, SemanticModel model)
    {
        foreach (var node in root.DescendantNodes())
        {
            Add(model.GetSymbolInfo(node).Symbol);
            var type = model.GetTypeInfo(node);
            AddType(type.Type);
            AddType(type.ConvertedType);
            AddConversion(type.Type, type.ConvertedType);
            if (node is ExpressionSyntax expression) Add(model.GetConversion(expression).MethodSymbol);
            if (node is CastExpressionSyntax cast)
            {
                AddConversion(model.GetTypeInfo(cast.Expression).Type, type.Type);
                AddConversion(type.Type, model.GetTypeInfo(cast.Expression).Type);
            }
            if (node is ForEachStatementSyntax loop)
            {
                var info = model.GetForEachStatementInfo(loop);
                Add(info.GetEnumeratorMethod);
                Add(info.MoveNextMethod);
                Add(info.CurrentProperty);
                Add(info.DisposeMethod);
                AddType(info.ElementType);
            }
        }
    }

    private bool IsStub(ISymbol symbol) =>
        symbol.ContainingAssembly is { } assembly && assembly.Locations.All(l => l.IsInMetadata) && !official.Contains(assembly.Name);

    private void Add(ISymbol? symbol)
    {
        switch (symbol)
        {
            case ITypeSymbol type:
                AddType(type);
                return;
            case ILocalSymbol local:
                AddType(local.Type);
                return;
            case IMethodSymbol or IPropertySymbol or IFieldSymbol or IEventSymbol:
                break;
            default:
                return;
        }

        if (symbol is IMethodSymbol { ReducedFrom: { } extension }) symbol = extension;
        if (symbol is IMethodSymbol { AssociatedSymbol: { } owner }) symbol = owner;
        AddType(symbol.ContainingType);
        if (symbol is IMethodSymbol generic) foreach (var argument in generic.TypeArguments) AddType(argument);
        symbol = symbol.OriginalDefinition;
        // The compiler calls the first declaration of an overridden member.
        while (Overridden(symbol) is { } first) symbol = first.OriginalDefinition;
        if (!IsStub(symbol) || symbol is IMethodSymbol { MethodKind: MethodKind.DelegateInvoke or MethodKind.BuiltinOperator }) return;
        if (symbol is IMethodSymbol { MethodKind: MethodKind.Constructor, Parameters.IsEmpty: true, ContainingType.IsValueType: true }) return;
        AddType(symbol.ContainingType);
        if (!types[symbol.ContainingType].Add(symbol)) return;
        if (symbol is IMethodSymbol { MethodKind: MethodKind.UserDefinedOperator } op) AddPartner(op);
        AddSignature(symbol);
    }

    private static ISymbol? Overridden(ISymbol symbol) => symbol switch
    {
        IMethodSymbol m => m.OverriddenMethod,
        IPropertySymbol p => p.OverriddenProperty,
        IEventSymbol e => e.OverriddenEvent,
        _ => null,
    };

    // C# wants == and != together, and < with >.
    private void AddPartner(IMethodSymbol op)
    {
        var partner = op.Name switch
        {
            "op_Equality" => "op_Inequality", "op_Inequality" => "op_Equality",
            "op_LessThan" => "op_GreaterThan", "op_GreaterThan" => "op_LessThan",
            "op_LessThanOrEqual" => "op_GreaterThanOrEqual", "op_GreaterThanOrEqual" => "op_LessThanOrEqual",
            _ => null,
        };
        if (partner == null) return;
        Add(op.ContainingType.GetMembers(partner).OfType<IMethodSymbol>().First(m => m.Parameters.Select(p => p.Type)
            .SequenceEqual(op.Parameters.Select(p => p.Type), SymbolEqualityComparer.Default)));
    }

    private void AddSignature(ISymbol symbol)
    {
        switch (symbol)
        {
            case IFieldSymbol f when f.ContainingType.TypeKind != TypeKind.Enum:
                AddType(f.Type);
                break;
            case IPropertySymbol p:
                AddType(p.Type);
                foreach (var parameter in p.Parameters) AddType(parameter.Type);
                break;
            case IEventSymbol e:
                AddType(e.Type);
                break;
            case IMethodSymbol m:
                AddType(m.ReturnType);
                foreach (var parameter in m.Parameters) AddType(parameter.Type);
                break;
        }
    }

    private void AddType(ITypeSymbol? type)
    {
        if (type is IArrayTypeSymbol array) AddType(array.ElementType);
        if (type is not INamedTypeSymbol named || named.TypeKind == TypeKind.Error) return;
        foreach (var argument in named.TypeArguments) AddType(argument);
        named = named.OriginalDefinition;
        if (!IsStub(named) || !types.TryAdd(named, new(SymbolEqualityComparer.Default))) return;
        AddType(named.ContainingType);
        AddType(named.BaseType);
        if (named.TypeKind == TypeKind.Delegate) AddSignature(named.DelegateInvokeMethod!);
    }

    // An interface is written for a type only where the mod uses the one as the other.
    private void AddConversion(ITypeSymbol? from, ITypeSymbol? to)
    {
        if (from is not INamedTypeSymbol || to is not INamedTypeSymbol { TypeKind: TypeKind.Interface } target) return;
        for (var type = from; type != null; type = type.BaseType)
        {
            if (!IsStub(type)) continue;
            var definition = (INamedTypeSymbol)type.OriginalDefinition;
            var declared = definition.Interfaces.Where(i => i.AllInterfaces.Prepend(i)
                .Any(j => SymbolEqualityComparer.Default.Equals(j.OriginalDefinition, target.OriginalDefinition))).ToArray();
            if (declared.Length == 0) continue;
            var found = definition.AllInterfaces.First(j => SymbolEqualityComparer.Default.Equals(j.OriginalDefinition, target.OriginalDefinition));
            if (!interfaces.TryGetValue(definition, out var set)) interfaces[definition] = set = new(SymbolEqualityComparer.Default);
            set.Add(found);
            AddType(found);
            return;
        }
    }

    public IEnumerable<(string Assembly, string Text)> Write()
    {
        foreach (var assembly in types.Keys.GroupBy(t => t.ContainingAssembly, SymbolEqualityComparer.Default)
            .OrderBy(g => g.Key!.Name, StringComparer.Ordinal))
        {
            var identity = ((IAssemblySymbol)assembly.Key!).Identity;
            if (identity.HasPublicKey) throw new InvalidOperationException(identity.Name + " has a strong name: a stand-in needs its key.");
            var text = new StringBuilder();
            text.Append("// Generated by tools/refs. Declarations only: see ref/README.md.\n");
            text.Append($"[assembly: System.Reflection.AssemblyVersion(\"{identity.Version}\")]\n");
            foreach (var space in assembly.Where(t => t.ContainingType == null)
                .GroupBy(t => t.ContainingNamespace.IsGlobalNamespace ? "" : t.ContainingNamespace.ToDisplayString()).OrderBy(g => g.Key, StringComparer.Ordinal))
            {
                text.Append('\n');
                if (space.Key != "") text.Append($"namespace {space.Key}\n{{\n");
                var first = true;
                foreach (var type in Sorted(space))
                {
                    if (!first) text.Append('\n');
                    first = false;
                    WriteType(text, type, space.Key == "" ? "" : "    ");
                }
                if (space.Key != "") text.Append("}\n");
            }
            yield return (identity.Name, text.ToString());
        }
    }

    private static IEnumerable<INamedTypeSymbol> Sorted(IEnumerable<INamedTypeSymbol> found) =>
        found.OrderBy(t => t.Name, StringComparer.Ordinal).ThenBy(t => t.Arity);

    private void WriteType(StringBuilder text, INamedTypeSymbol type, string indent)
    {
        if (type.TypeKind == TypeKind.Delegate)
        {
            var invoke = type.DelegateInvokeMethod!;
            text.Append($"{indent}public delegate {Return(invoke)} {NameOf(type)}({Parameters(invoke.Parameters)});\n");
            return;
        }

        INamedTypeSymbol[] implemented = interfaces.TryGetValue(type, out var set)
            ? [.. set.OrderBy(i => i.ToDisplayString(Names), StringComparer.Ordinal)] : [];
        string[] bases = [.. BaseOf(type), .. implemented.Select(i => i.ToDisplayString(Names))];
        text.Append($"{indent}public {KindOf(type)} {NameOf(type)}{(bases.Length == 0 ? "" : " : " + string.Join(", ", bases))}\n{indent}{{\n");

        var inner = indent + "    ";
        var members = types[type];
        var lines = type.TypeKind == TypeKind.Enum
            ? members.Cast<IFieldSymbol>().OrderBy(f => f.ConstantValue).Select(value => $"{value.Name} = {value.ConstantValue},")
            : MembersOf(type, members, implemented);
        foreach (var line in lines) text.Append(inner + line + "\n");

        var nested = Sorted(types.Keys.Where(t => SymbolEqualityComparer.Default.Equals(t.ContainingType, type))).ToArray();
        for (var i = 0; i < nested.Length; i++)
        {
            if (i > 0 || members.Count > 0) text.Append('\n');
            WriteType(text, nested[i], inner);
        }
        text.Append($"{indent}}}\n");
    }

    // With the type parameters, without the types around it.
    private static string NameOf(INamedTypeSymbol type)
    {
        var name = type.ToDisplayString(SymbolDisplayFormat.MinimallyQualifiedFormat.WithMemberOptions(SymbolDisplayMemberOptions.None)
            .WithKindOptions(SymbolDisplayKindOptions.None));
        return name[(name.LastIndexOf('.', name.Contains('<') ? name.IndexOf('<') : name.Length - 1) + 1)..];
    }

    private static string KindOf(INamedTypeSymbol type) => type.TypeKind switch
    {
        TypeKind.Enum => "enum",
        TypeKind.Interface => "interface",
        TypeKind.Struct => "struct",
        _ => (type.IsStatic ? "static " : type.IsSealed ? "sealed " : type.IsAbstract ? "abstract " : "") + "class",
    };

    // The base class, or the number type of an enum, if it has to be written.
    private static IEnumerable<string> BaseOf(INamedTypeSymbol type)
    {
        if (type.TypeKind == TypeKind.Enum)
        {
            if (type.EnumUnderlyingType!.SpecialType != SpecialType.System_Int32) yield return type.EnumUnderlyingType.ToDisplayString(Names);
        }
        // A base from an assembly that build.sh does not refer to is unknown to the compiler, here as there.
        else if (type is { TypeKind: TypeKind.Class, BaseType: { SpecialType: SpecialType.None, TypeKind: not TypeKind.Error } parent })
        {
            yield return parent.ToDisplayString(Names);
        }
    }

    private IEnumerable<string> MembersOf(INamedTypeSymbol type, HashSet<ISymbol> members, INamedTypeSymbol[] implemented)
    {
        foreach (var member in members.OrderBy(m => m.Name, StringComparer.Ordinal).ThenBy(m => m.ToDisplayString(Names), StringComparer.Ordinal))
        {
            yield return Member(member, type.TypeKind == TypeKind.Interface);
        }
        if (NeedsPlainConstructor(type, members)) yield return $"internal {type.Name}() {{ throw null; }}";
        if (type.TypeKind == TypeKind.Interface) yield break;
        foreach (var wanted in implemented.SelectMany(i => i.AllInterfaces.Prepend(i)).Distinct(SymbolEqualityComparer.Default).Cast<INamedTypeSymbol>())
        {
            foreach (var member in wanted.GetMembers().Where(m => m is IPropertySymbol or IMethodSymbol { MethodKind: MethodKind.Ordinary }))
            {
                if (IsStub(wanted) && !types[wanted.OriginalDefinition].Contains(member.OriginalDefinition)) continue;
                yield return Explicit(wanted, member);
            }
        }
    }

    // A constructor with parameters takes away the one that the derived classes call.
    private bool NeedsPlainConstructor(INamedTypeSymbol type, HashSet<ISymbol> members)
    {
        var constructors = members.OfType<IMethodSymbol>().Where(m => m.MethodKind == MethodKind.Constructor).ToArray();
        return constructors.Length > 0 && constructors.All(c => !c.Parameters.IsEmpty)
            && types.Keys.Any(t => SymbolEqualityComparer.Default.Equals(t.BaseType?.OriginalDefinition, type));
    }

    private static string Explicit(INamedTypeSymbol wanted, ISymbol member) => member is IPropertySymbol p
        ? $"{p.Type.ToDisplayString(Names)} {wanted.ToDisplayString(Names)}.{p.Name} {{ {(p.GetMethod != null ? "get { throw null; } " : "")}{(p.SetMethod != null ? "set { throw null; } " : "")}}}"
        : $"{Return((IMethodSymbol)member)} {wanted.ToDisplayString(Names)}.{member.Name}({Parameters(((IMethodSymbol)member).Parameters)}) {{ throw null; }}";

    private string Member(ISymbol member, bool inInterface)
    {
        var start = inInterface ? "" : "public " + (member.IsStatic ? "static " : member.IsVirtual || member.IsAbstract ? "virtual " : "");
        var body = inInterface ? ";" : " { throw null; }";
        switch (member)
        {
            case IFieldSymbol { IsConst: true } f:
                return $"public const {f.Type.ToDisplayString(Names)} {Name(f)} = {Literal(f.Type, f.ConstantValue)};";
            case IFieldSymbol f:
                return $"{start}{(f.IsReadOnly ? "readonly " : "")}{(f.IsVolatile ? "volatile " : "")}{f.Type.ToDisplayString(Names)} {Name(f)};";
            case IEventSymbol e:
                return $"{start}event {e.Type.ToDisplayString(Names)} {Name(e)}{(inInterface ? ";" : " { add { throw null; } remove { throw null; } }")}";
            case IPropertySymbol p:
                var get = p.GetMethod != null && Calls(p, "get_");
                var set = p.SetMethod is { DeclaredAccessibility: Accessibility.Public } && Calls(p, "set_");
                if (!get && !set) get = true;
                var name = p.IsIndexer ? $"this[{Parameters(p.Parameters)}]" : Name(p);
                return $"{start}{p.Type.ToDisplayString(Names)} {name} {{ {(get ? "get" + body.Trim(' ').Insert(0, inInterface ? "" : " ") + " " : "")}{(set ? "set" + body + " " : "")}}}";
            case IMethodSymbol { MethodKind: MethodKind.Constructor } c:
                return $"public {c.ContainingType.Name}({Parameters(c.Parameters)}) {{ throw null; }}";
            case IMethodSymbol { MethodKind: MethodKind.Conversion } c:
                return $"public static {(c.Name == "op_Implicit" ? "implicit" : "explicit")} operator {Return(c)}({Parameters(c.Parameters)}) {{ throw null; }}";
            case IMethodSymbol { MethodKind: MethodKind.UserDefinedOperator } o:
                return $"public static {Return(o)} operator {SyntaxFacts.GetText(SyntaxFacts.GetOperatorKind(o.Name))}({Parameters(o.Parameters)}) {{ throw null; }}";
            case IMethodSymbol m:
                var generic = m.TypeParameters.IsEmpty ? "" : "<" + string.Join(", ", m.TypeParameters.Select(t => t.Name)) + ">";
                return $"{start}{Return(m)} {Name(m)}{generic}({(m.IsExtensionMethod ? "this " : "")}{Parameters(m.Parameters)}){Constraints(m)}{body}";
            default:
                throw new InvalidOperationException("No form for " + member);
        }
    }

    private bool Calls(IPropertySymbol p, string prefix) =>
        accessors.Contains($"{p.ContainingType.MetadataName}.{prefix}{p.MetadataName}") || accessors.Contains($"?.{prefix}{p.MetadataName}");

    // Only those that change what the compiler accepts for a type parameter as such.
    private static string Constraints(IMethodSymbol method) => string.Concat(method.TypeParameters
        .Where(t => t.HasReferenceTypeConstraint || t.HasValueTypeConstraint)
        .Select(t => $" where {t.Name} : {(t.HasValueTypeConstraint ? "struct" : "class")}"));

    private static string Name(ISymbol symbol) =>
        SyntaxFacts.GetKeywordKind(symbol.Name) == SyntaxKind.None ? symbol.Name : "@" + symbol.Name;

    private static string Return(IMethodSymbol method) => method.ReturnsVoid ? "void" : method.ReturnType.ToDisplayString(Names);

    private static string Parameters(IEnumerable<IParameterSymbol> parameters) => string.Join(", ", parameters.Select(p =>
        (p.IsParams ? "params " : "") + p.RefKind switch { RefKind.Ref => "ref ", RefKind.Out => "out ", RefKind.In => "in ", _ => "" }
        + p.Type.ToDisplayString(Names) + " " + Name(p)
        + (p.HasExplicitDefaultValue ? " = " + Literal(p.Type, p.ExplicitDefaultValue) : "")));

    private static string Literal(ITypeSymbol type, object? value) => value == null
        ? type.IsReferenceType ? "null" : $"default({type.ToDisplayString(Names)})"
        : type.TypeKind == TypeKind.Enum ? string.Create(System.Globalization.CultureInfo.InvariantCulture, $"({type.ToDisplayString(Names)})({value})")
        : value is float f && float.IsPositiveInfinity(f) ? "float.PositiveInfinity"
        : value is float n && float.IsNegativeInfinity(n) ? "float.NegativeInfinity"
        : value is float x ? x.ToString("R", System.Globalization.CultureInfo.InvariantCulture) + "f"
        : SymbolDisplay.FormatPrimitive(value, true, false)!;
}
