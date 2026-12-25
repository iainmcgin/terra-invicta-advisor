using System.Collections.Immutable;
using System.Reflection.Emit;
using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using System.Reflection.PortableExecutable;

namespace TerraInvictaAdvisor.Tests;

// A type as a signature names it. `Assembly` is null for the scanned assembly's own types.
// `Arguments` holds the type arguments, or the element type of an array.
internal sealed record TypeUse(string? Assembly, string Name, ImmutableArray<TypeUse> Arguments)
{
    public bool IsGame => AssemblyRules.GameAssemblies.Contains(Assembly);

    public bool MentionsGame => IsGame || Arguments.Any(a => a.MentionsGame);

    // Such as the T of a generic method: what it stands for is not known here.
    public bool MentionsTypeParameter => Name.StartsWith('!') || Arguments.Any(a => a.MentionsTypeParameter);

    // Such as object[]: it can hold game objects without saying so.
    public bool MentionsObject => Name == "System.Object" || Arguments.Any(a => a.MentionsObject);

    // Without namespaces, as the allowlist writes parameters.
    public string ShortName
    {
        get
        {
            var name = Name[(Name.LastIndexOf('.') + 1)..];
            var tick = name.IndexOf('`');
            if (tick >= 0) name = name[..tick];
            if (Arguments.IsEmpty) return name;
            var arguments = string.Join(", ", Arguments.Select(a => a.ShortName));
            return name == "[]" ? arguments + "[]" : $"{name}<{arguments}>";
        }
    }
}

// `Parameters` is null for a field.
internal sealed record MemberUse(TypeUse Type, string Name, string? Parameters)
{
    // Of a call to a generic method.
    public ImmutableArray<TypeUse> TypeArguments { get; init; } = [];

    public string FullName => $"{Type.Name}.{Name}";

    public string Signature => Parameters == null ? FullName : $"{FullName}({Parameters})";
}

// `Operand` is a MemberUse, a TypeUse, a string, or null for anything else. `Targets` holds the
// offsets a branch can jump to.
internal sealed record Instruction(int Offset, OpCode OpCode, object? Operand, int[] Targets)
{
    public MemberUse? Member => Operand as MemberUse;
}

internal sealed record FieldUse(string Owner, string Name, TypeUse Type);

internal sealed record MethodCode(string Type, string Name, IReadOnlyList<Instruction> Instructions)
{
    public required bool IsPrivate { get; init; }

    public required bool IsNeverInlined { get; init; }

    public required TypeUse Returns { get; init; }

    public required ImmutableArray<TypeUse> ParameterTypes { get; init; }

    private readonly HashSet<int> targets = Instructions.SelectMany(i => i.Targets).ToHashSet();

    // False when a branch can enter between or at these instructions. What the ones before a call
    // push is then not always what the call gets: `a || b` can end in the constant 1.
    public bool RunsStraight(int first, int last) =>
        !Enumerable.Range(first, last - first + 1).Any(i => targets.Contains(Instructions[i].Offset));

    // The class in the source, because the compiler puts lambdas and iterators into nested types.
    public string OutermostType => Type.Split('+')[0];

    public string FullName => $"{Type}.{Name}";
}

// What an assembly refers to and what its methods do, read from its bytes. Nothing is loaded.
internal sealed class AssemblyScan
{
    private static readonly Dictionary<short, OpCode> OpCodesByValue = typeof(OpCodes).GetFields()
        .Select(f => (OpCode)f.GetValue(null)!).ToDictionary(o => o.Value);

    private readonly MetadataReader metadata;
    private readonly TypeNames names = new();

    public AssemblyScan(byte[] assembly)
    {
        using var file = new PEReader(ImmutableArray.Create(assembly));
        metadata = file.GetMetadataReader();
        Assemblies = metadata.AssemblyReferences
            .Select(h => metadata.GetString(metadata.GetAssemblyReference(h).Name)).ToList();
        Types = metadata.TypeReferences.Select(h => names.GetTypeFromReference(metadata, h, 0)).ToList();
        Parents = metadata.TypeDefinitions.Select(metadata.GetTypeDefinition)
            .SelectMany(t => t.GetInterfaceImplementations()
                .Select(i => metadata.GetInterfaceImplementation(i).Interface).Append(t.BaseType))
            .Where(h => !h.IsNil).Select(TypeOf).ToList();
        OwnTypes = metadata.TypeDefinitions.Select(h => names.GetTypeFromDefinition(metadata, h, 0).Name).ToList();
        Members = metadata.MemberReferences.Select(h => MemberOf(h)!).ToList();
        Fields = metadata.FieldDefinitions.Select(metadata.GetFieldDefinition)
            .Select(f => new FieldUse(names.GetTypeFromDefinition(metadata, f.GetDeclaringType(), 0).Name,
                metadata.GetString(f.Name), f.DecodeSignature(names, null)))
            .ToList();
        NativeMethods = metadata.MethodDefinitions.Select(metadata.GetMethodDefinition)
            .Where(m => m.Attributes.HasFlag(System.Reflection.MethodAttributes.PinvokeImpl))
            .Select(m => $"{names.GetTypeFromDefinition(metadata, m.GetDeclaringType(), 0).Name}.{metadata.GetString(m.Name)}")
            .ToList();
        Methods = metadata.MethodDefinitions.Select(metadata.GetMethodDefinition)
            .Where(m => m.RelativeVirtualAddress != 0)
            .Select(m => (Method: m, Signature: m.DecodeSignature(names, null)))
            .Select(m => new MethodCode(
                names.GetTypeFromDefinition(metadata, m.Method.GetDeclaringType(), 0).Name,
                metadata.GetString(m.Method.Name),
                Decode(file.GetMethodBody(m.Method.RelativeVirtualAddress).GetILReader()))
            {
                IsPrivate = (m.Method.Attributes & System.Reflection.MethodAttributes.MemberAccessMask) == System.Reflection.MethodAttributes.Private,
                IsNeverInlined = m.Method.ImplAttributes.HasFlag(System.Reflection.MethodImplAttributes.NoInlining),
                Returns = m.Signature.ReturnType,
                ParameterTypes = m.Signature.ParameterTypes,
            })
            .ToList();
    }

    public IReadOnlyList<string> Assemblies { get; }

    // The tables list every reference, wherever it is used: code, signatures, attributes, tokens.
    public IReadOnlyList<TypeUse> Types { get; }

    // Base types and interfaces of the assembly's own types.
    public IReadOnlyList<TypeUse> Parents { get; }

    // The assembly's own types, nested ones too.
    public IReadOnlyList<string> OwnTypes { get; }

    public IReadOnlyList<MemberUse> Members { get; }

    // The assembly's own.
    public IReadOnlyList<FieldUse> Fields { get; }

    public IReadOnlyList<string> NativeMethods { get; }

    public IReadOnlyList<MethodCode> Methods { get; }

    private List<Instruction> Decode(BlobReader il)
    {
        var instructions = new List<Instruction>();
        while (il.RemainingBytes > 0)
        {
            var offset = il.Offset;
            int first = il.ReadByte();
            var code = OpCodesByValue[first == 0xFE ? (short)(0xFE00 | il.ReadByte()) : (short)first];
            object? operand = null;
            int[] targets = [];
            switch (code.OperandType)
            {
                case OperandType.InlineNone:
                    break;
                case OperandType.ShortInlineBrTarget:
                    int near = il.ReadSByte();
                    targets = [il.Offset + near];
                    break;
                case OperandType.InlineBrTarget:
                    var far = il.ReadInt32();
                    targets = [il.Offset + far];
                    break;
                case OperandType.ShortInlineI:
                case OperandType.ShortInlineVar:
                    il.ReadByte();
                    break;
                case OperandType.InlineVar:
                    il.ReadInt16();
                    break;
                case OperandType.InlineI8:
                case OperandType.InlineR:
                    il.ReadInt64();
                    break;
                case OperandType.InlineSwitch:
                    var jumps = new int[il.ReadInt32()];
                    for (var i = 0; i < jumps.Length; i++) jumps[i] = il.ReadInt32();
                    targets = Array.ConvertAll(jumps, j => il.Offset + j);
                    break;
                case OperandType.InlineString:
                    operand = metadata.GetUserString(MetadataTokens.UserStringHandle(il.ReadInt32() & 0xFFFFFF));
                    break;
                case OperandType.InlineField:
                case OperandType.InlineMethod:
                case OperandType.InlineTok:
                case OperandType.InlineType:
                    var handle = MetadataTokens.EntityHandle(il.ReadInt32());
                    operand = (object?)MemberOf(handle) ?? TypeOf(handle);
                    break;
                default: // Four bytes: numbers, the signature of a calli.
                    il.ReadInt32();
                    break;
            }
            instructions.Add(new Instruction(offset, code, operand, targets));
        }
        return instructions;
    }

    private TypeUse TypeOf(EntityHandle handle) => handle.Kind switch
    {
        HandleKind.TypeReference => names.GetTypeFromReference(metadata, (TypeReferenceHandle)handle, 0),
        HandleKind.TypeDefinition => names.GetTypeFromDefinition(metadata, (TypeDefinitionHandle)handle, 0),
        // The definition behind a generic instance, with its arguments.
        HandleKind.TypeSpecification => metadata.GetTypeSpecification((TypeSpecificationHandle)handle).DecodeSignature(names, null),
        _ => throw new BadImageFormatException($"Unexpected {handle.Kind} where a type belongs."),
    };

    // Null when the handle is a type.
    private MemberUse? MemberOf(EntityHandle handle)
    {
        switch (handle.Kind)
        {
            case HandleKind.MethodSpecification:
                var generic = metadata.GetMethodSpecification((MethodSpecificationHandle)handle);
                return MemberOf(generic.Method)! with { TypeArguments = generic.DecodeSignature(names, null) };
            case HandleKind.MethodDefinition:
                var method = metadata.GetMethodDefinition((MethodDefinitionHandle)handle);
                return new MemberUse(TypeOf(method.GetDeclaringType()), metadata.GetString(method.Name),
                    ParametersOf(method.DecodeSignature(names, null)));
            case HandleKind.FieldDefinition:
                var field = metadata.GetFieldDefinition((FieldDefinitionHandle)handle);
                return new MemberUse(TypeOf(field.GetDeclaringType()), metadata.GetString(field.Name), null);
            case HandleKind.MemberReference:
                var member = metadata.GetMemberReference((MemberReferenceHandle)handle);
                var parameters = member.GetKind() == MemberReferenceKind.Field
                    ? null
                    : ParametersOf(member.DecodeMethodSignature(names, null));
                return new MemberUse(TypeOf(member.Parent), metadata.GetString(member.Name), parameters);
            default:
                return null;
        }
    }

    private static string ParametersOf(MethodSignature<TypeUse> signature) =>
        string.Join(", ", signature.ParameterTypes.Select(p => p.ShortName));

    private sealed class TypeNames : ISignatureTypeProvider<TypeUse, object?>
    {
        private static TypeUse Plain(string? assembly, string name) => new(assembly, name, []);

        public TypeUse GetTypeFromReference(MetadataReader reader, TypeReferenceHandle handle, byte rawTypeKind)
        {
            var type = reader.GetTypeReference(handle);
            var name = reader.GetString(type.Name);
            if (type.ResolutionScope.Kind == HandleKind.TypeReference)
            {
                var outer = GetTypeFromReference(reader, (TypeReferenceHandle)type.ResolutionScope, 0);
                return Plain(outer.Assembly, $"{outer.Name}+{name}");
            }
            var assembly = type.ResolutionScope.Kind == HandleKind.AssemblyReference
                ? reader.GetString(reader.GetAssemblyReference((AssemblyReferenceHandle)type.ResolutionScope).Name)
                : null;
            return Plain(assembly, Qualified(reader, type.Namespace, name));
        }

        public TypeUse GetTypeFromDefinition(MetadataReader reader, TypeDefinitionHandle handle, byte rawTypeKind)
        {
            var type = reader.GetTypeDefinition(handle);
            var name = reader.GetString(type.Name);
            return type.IsNested
                ? Plain(null, $"{GetTypeFromDefinition(reader, type.GetDeclaringType(), 0).Name}+{name}")
                : Plain(null, Qualified(reader, type.Namespace, name));
        }

        private static string Qualified(MetadataReader reader, StringHandle space, string name) =>
            space.IsNil ? name : $"{reader.GetString(space)}.{name}";

        public TypeUse GetTypeFromSpecification(MetadataReader reader, object? context, TypeSpecificationHandle handle, byte rawTypeKind) =>
            reader.GetTypeSpecification(handle).DecodeSignature(this, context);

        public TypeUse GetGenericInstantiation(TypeUse type, ImmutableArray<TypeUse> arguments) => type with { Arguments = arguments };

        public TypeUse GetSZArrayType(TypeUse element) => new(null, "[]", [element]);

        public TypeUse GetArrayType(TypeUse element, ArrayShape shape) => GetSZArrayType(element);

        public TypeUse GetPrimitiveType(PrimitiveTypeCode code) => Plain(null, "System." + code);

        public TypeUse GetByReferenceType(TypeUse element) => element with { Name = element.Name + "&" };

        public TypeUse GetPointerType(TypeUse element) => element with { Name = element.Name + "*" };

        public TypeUse GetPinnedType(TypeUse element) => element;

        public TypeUse GetModifiedType(TypeUse modifier, TypeUse unmodified, bool isRequired) => unmodified;

        public TypeUse GetGenericTypeParameter(object? context, int index) => Plain(null, "!" + index);

        public TypeUse GetGenericMethodParameter(object? context, int index) => Plain(null, "!!" + index);

        public TypeUse GetFunctionPointerType(MethodSignature<TypeUse> signature) => Plain(null, "function pointer");
    }
}
