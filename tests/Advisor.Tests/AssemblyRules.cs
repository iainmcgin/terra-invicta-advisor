using System.Reflection.Emit;
using System.Text.RegularExpressions;

namespace TerraInvictaAdvisor.Tests;

// contract/game-api-allowlist.txt: `Type.Member  # reason`, or `Type.Member(ParameterTypes)  # reason`
// for one overload. A type has a line `Type  # reason` if no member of it is used, or if the mod casts to it.
internal sealed record AllowlistEntry(string Name, string Reason)
{
    public static List<AllowlistEntry> Parse(IEnumerable<string> lines) => lines
        .Where(l => l.Trim().Length > 0 && !l.StartsWith('#'))
        .Select(l => l.Split('#', 2))
        .Select(p => new AllowlistEntry(p[0].Trim(), p.Length == 1 ? "" : p[1].Trim()))
        .ToList();
}

// The rules that keep the mod from changing the game. Each returns what breaks it, so that the
// tests can apply it to the mod and to small assemblies that break it on purpose.
internal static class AssemblyRules
{
    public static readonly HashSet<string?> GameAssemblies = ["Assembly-CSharp", "Assembly-CSharp-firstpass"];

    private const string CoreSpace = "TerraInvictaAdvisor.Core.";
    private const string MainType = "TerraInvictaAdvisor.Main";
    private const string TradeWatchType = "TerraInvictaAdvisor.TradeWatch";
    // What Unity Mod Manager calls.
    private static readonly HashSet<string> Callbacks = ["Load", "OnGUI", "OnToggle", "OnUnload", "OnUpdate"];

    private const string WriterType = CoreSpace + "SnapshotWriter";
    private const string RepairType = CoreSpace + "DocumentRepair";

    private static readonly HashSet<string> AllowedAssemblies =
    [
        "Assembly-CSharp", "Newtonsoft.Json", "System", "System.Core", "Unity.TextMeshPro", "UnityEngine.CoreModule",
        "UnityEngine.IMGUIModule", "UnityEngine.UI", "UnityEngine.UIModule", "UnityModManager", "mscorlib",
    ];

    // Of the libraries that could reach the game or the disk on the mod's behalf.
    private static readonly HashSet<string> AllowedLibraryMembers =
    [
        "Newtonsoft.Json.JsonConverterAttribute..ctor",
        "Newtonsoft.Json.JsonPropertyAttribute..ctor",
        "Newtonsoft.Json.JsonPropertyAttribute.get_PropertyName",
        "Newtonsoft.Json.JsonPropertyAttribute.get_Required",
        "Newtonsoft.Json.JsonSerializer.Create",
        "Newtonsoft.Json.JsonSerializer.Serialize",
        "Newtonsoft.Json.JsonSerializerSettings..ctor",
        "Newtonsoft.Json.JsonSerializerSettings.set_ContractResolver",
        "Newtonsoft.Json.JsonSerializerSettings.set_Culture",
        "Newtonsoft.Json.JsonSerializerSettings.set_DefaultValueHandling",
        "Newtonsoft.Json.JsonSerializerSettings.set_Formatting",
        "Newtonsoft.Json.JsonSerializerSettings.set_NullValueHandling",
        "Newtonsoft.Json.Serialization.DefaultContractResolver..ctor",
        "TMPro.TMP_InputField.get_text",
        "TMPro.TMP_Text.get_text",
        "UnityEngine.Application.get_persistentDataPath",
        "UnityEngine.Application.get_version",
        "UnityEngine.Behaviour.get_enabled",
        "UnityEngine.Component.GetComponent",
        "UnityEngine.Component.get_gameObject",
        "UnityEngine.GUILayout.Label",
        "UnityEngine.GameObject.GetComponent",
        "UnityEngine.GameObject.get_activeInHierarchy",
        "UnityEngine.GameObject.get_activeSelf",
        "UnityEngine.GameObject.get_transform",
        "UnityEngine.Object.op_Equality",
        "UnityEngine.Object.op_Inequality",
        "UnityEngine.Transform.GetChild",
        "UnityEngine.Transform.get_childCount",
        "UnityEngine.UI.Selectable.get_interactable",
        "UnityModManagerNet.UnityModManager+ModEntry+ModLogger.Error",
        "UnityModManagerNet.UnityModManager+ModEntry+ModLogger.Log",
        "UnityModManagerNet.UnityModManager+ModEntry+ModLogger.LogException",
        "UnityModManagerNet.UnityModManager+ModEntry.Info",
        "UnityModManagerNet.UnityModManager+ModEntry.Logger",
        "UnityModManagerNet.UnityModManager+ModEntry.OnGUI",
        "UnityModManagerNet.UnityModManager+ModEntry.OnToggle",
        "UnityModManagerNet.UnityModManager+ModEntry.OnUnload",
        "UnityModManagerNet.UnityModManager+ModEntry.OnUpdate",
        "UnityModManagerNet.UnityModManager+ModInfo.Version",
    ];

    // Beginnings of full type names.
    public static readonly string[] ForbiddenTypes =
    [
        "HarmonyLib", "Microsoft.Win32", "System.Console", "System.Diagnostics.Process", "System.IO.Pipes",
        "System.Linq.Parallel", "System.Net", "System.Random", "System.Runtime.InteropServices", "System.Security.Cryptography",
        "System.Threading.SynchronizationContext", "System.Threading.Tasks", "System.Threading.ThreadPool", "System.Threading.Timer", "System.Timers",
        "UnityEngine.Input", "UnityEngine.Networking", "UnityEngine.Random",
    ];

    // BeginInvoke runs any delegate on the thread pool.
    public static readonly string[] ForbiddenMembers = ["ApplyAugmentation", "BeginInvoke", "GainIntel", "GetMissionOutcome", "SetIntel"];

    // The compiler uses it in every iterator.
    private const string AllowedEnvironmentMember = "System.Environment.get_CurrentManagedThreadId";

    // Ways to reach a member without a reference to it.
    public static readonly string[] ReflectionTypes =
    [
        "Microsoft.CSharp.", "System.Activator", "System.AppDomain", "System.ComponentModel.", "System.Linq.Expressions.", "System.Reflection.",
        "System.Runtime.CompilerServices.CallSite", "System.Runtime.CompilerServices.Unsafe", "System.Runtime.Serialization.", "System.Type",
    ];

    public static readonly string[] DelegateReflection =
        ["System.Delegate.CreateDelegate", "System.Delegate.DynamicInvoke", "System.Delegate.get_Method"];

    // Compare or name types and members, and cannot read or change a value.
    private static readonly HashSet<string> HarmlessReflection =
    [
        "System.Reflection.FieldInfo.op_Equality", "System.Reflection.FieldInfo.op_Inequality",
        "System.Reflection.MemberInfo.get_Name", "System.Reflection.MethodInfo.op_Equality",
        "System.Type.GetTypeFromHandle", "System.Type.IsAssignableFrom", "System.Type.get_FullName",
        "System.Type.get_IsClass", "System.Type.op_Equality", "System.Type.op_Inequality",
    ];

    // The one type that may read private fields of the game. Its code must name each field with
    // constants, as `typeof(Type).GetField("Field", <flags>)`, or for a class that the compiler made,
    // `typeof(Type).GetNestedType("Class", <flags>).GetField(...)`. Then the names are in the DLL.
    private const string PrivateStateType = "TerraInvictaAdvisor.PrivateState";

    // `Reason` says why the public members will not do. FieldInfo.GetValue runs no code of the game,
    // except that a static field's class is initialized first. Both such classes here only create
    // their own empty objects. What is read is looked at and never changed: GameCollectionChanges,
    // GameFieldWrites and PrivateStateHandedOut check that.
    private sealed record ApprovedRead(string Name, string Reason)
    {
        public override string ToString() => $"private read of {Name}";
    }

    private const string GameSpace = "PavonisInteractive.TerraInvicta.";

    private static readonly ApprovedRead[] ApprovedReads =
    [
        new(GameSpace + "TISpaceFleetState.displayNameByFaction", "GetDisplayName stores a new name in the save when there is none"),
        new(GameSpace + "TIFactionState.dirtyResourcesTracker", "GetYearlyIncome recalculates a dirty income and raises an event"),
        new(GameSpace + "TIFactionState.missionControlUsageDataDirty", "GetMissionControlUsage recalculates a dirty total and raises an event"),
        new(GameSpace + "TITimeState.currentDateTime", "Now makes a copy, which would be a new object on every frame"),
        new(GameSpace + "GameStateManager.time", "Time fills it, and the date of a load is read while a worker may run"),
        new(GameSpace + "GameStateManager.factions", "AllFactions fills it, and the worker gate asks before anything may be written"),
        new(GameSpace + "Tasks.AICouncilorMissionPlanner+<>c.<>9__97_0", "nothing else says whether the game has planned missions in this process"),
        new(GameSpace + "Tasks.AICouncilorMissionPlanner+<>c.<PlanMissions>b__97_0", "shows that the field above still belongs to PlanMissions; never called"),
        new(GameSpace + "CouncilorMissionCanvasController.currentTarget", "no public member has the target that the panel shows"),
        new(GameSpace + "CouncilorMissionCanvasController.resourcesSpend", "no public member has the spend that the panel shows"),
        new(GameSpace + "HabitatsScreenController.showAvailableModules", "no public member says which of its two lists the screen shows"),
        new(GameSpace + "NotificationScreenController.currentItem", "no public member has the message in the alert box"),
        new(GameSpace + "NotificationScreenController.activeMission", "no public member has the mission that the trade window is about"),
        new(GameSpace + "DiplomacyController.isThisAnAIOffer", "only OnClickTradeButton and EvaluateTrade ask for it, and both change the trade"),
        new(GameSpace + "ResearchScreenController.selectedProjectEntry", "no public member has the project selected in the list"),
        new(GameSpace + "ResearchScreenController.selectedTechEntry", "no public member has the tech selected in the list"),
        new(GameSpace + "ResearchScreenController.cachedSelectedTech", "no public member has the tech selected in the tree"),
    ];

    // Answers, and the list of factions for the worker gate in a form that has no way to change it.
    private static readonly HashSet<string> Answers = ["Void", "Boolean", "Int32", "Single", "String", "Func<Boolean>", "Func<IReadOnlyList<TIFactionState>>"];

    // What PrivateState is asked about. A delegate or a list would be a way to hand an object out.
    private static readonly HashSet<string> Questions =
    [
        "CouncilorAttribute", "CouncilorMissionCanvasController", "DiplomacyController", "FactionResource", "HabitatsScreenController", "NotificationScreenController",
        "ResearchScreenController", "TICouncilorState", "TIFactionState", "TISpaceFleetState", "TITimeState",
    ];

    // DocumentRepair gets only the mod's own documents: JsonText takes no other type, and
    // DocumentModelTests checks what they can hold.
    private static readonly HashSet<string> RepairReflection =
    [
        "System.Reflection.MemberInfo.GetCustomAttributes(Type, Boolean)",
        "System.Reflection.PropertyInfo.GetValue(Object, Object[])",
        "System.Reflection.PropertyInfo.SetValue(Object, Object, Object[])",
        "System.Reflection.PropertyInfo.get_PropertyType()",
        "System.Reflection.PropertyInfo.op_Inequality(PropertyInfo, PropertyInfo)",
        "System.Type.GetProperties()",
        "System.Type.GetProperty(String)",
    ];

    // Type, and the only types that may create one.
    private static readonly Dictionary<string, string[]> Creators = new()
    {
        [WriterType] = [MainType, WriterType],
        [RepairType] = [CoreSpace + "JsonText"],
    };

    private static readonly HashSet<string> CollectionChanges =
    [
        "Add", "AddAfter", "AddBefore", "AddFirst", "AddLast", "AddOrUpdate", "AddRange", "Clear", "CopyTo", "Dequeue", "Enqueue",
        "ExceptWith", "GetOrAdd", "Insert", "InsertRange", "IntersectWith", "Pop", "Push", "Remove", "RemoveAll", "RemoveAt",
        "RemoveFirst", "RemoveLast", "RemoveRange", "RemoveWhere", "Reverse", "SetByIndex", "Sort", "SymmetricExceptWith", "TryAdd",
        "TryDequeue", "TryPop", "TryRemove", "TryTake", "TryUpdate", "UnionWith", "set_Item",
    ];

    // Collections that do not say what they hold.
    private static readonly HashSet<string> UntypedCollections =
    [
        "System.Collections.ArrayList", "System.Collections.Hashtable", "System.Collections.ICollection",
        "System.Collections.IDictionary", "System.Collections.IList", "System.Collections.Queue",
        "System.Collections.SortedList", "System.Collections.Stack",
    ];

    // Methods that fill a collection or array of their own.
    private static readonly HashSet<string> OwnCollections =
    [
        "TerraInvictaAdvisor.Collectors.AllCouncilors: System.Collections.Generic.List`1.AddRange",
        "TerraInvictaAdvisor.Core.TemporaryRefs`1.For: System.Collections.Generic.List`1.Add",
        "TerraInvictaAdvisor.Core.WorkerGate`1.AnyMarked: System.Collections.Generic.List`1.RemoveAt",
        "TerraInvictaAdvisor.Core.WorkerGate`1.Watch: System.Collections.Generic.List`1.Add",
        "TerraInvictaAdvisor.OddsSource.SpendsOf: array element",
    ];

    private static readonly HashSet<string> ArrayChanges =
        ["Clear", "ConstrainedCopy", "Copy", "CopyTo", "Fill", "Initialize", "Resize", "Reverse", "SetValue", "Sort"];

    // Methods that turn any object they are given into text.
    private static readonly HashSet<string> TextTypes =
    [
        "System.Convert", "System.IO.StringWriter", "System.IO.TextWriter",
        "System.Runtime.CompilerServices.FormattableStringFactory", "System.String", "System.Text.StringBuilder",
    ];

    private static readonly HashSet<string> TextMembers =
        ["Append", "AppendFormat", "AppendJoin", "Concat", "Create", "Format", "Insert", "Join", "ToString", "Write", "WriteLine"];

    // Core is also compiled without the game (tests/Advisor.Core), so it cannot name a game type. It
    // can still be given one, as the T of a generic method or class.
    private static bool IsCore(MethodCode method) => method.Type.StartsWith(CoreSpace, StringComparison.Ordinal);

    // The file system. The rest of System.IO is text in memory, path strings and exceptions.
    private static bool IsFileAccess(MemberUse member) =>
        member.Type.Name.StartsWith("System.IO.", StringComparison.Ordinal)
        && member.Type.Name is not ("System.IO.Path" or "System.IO.StringWriter" or "System.IO.StringReader"
            or "System.IO.TextWriter" or "System.IO.TextReader" or "System.IO.MemoryStream")
        && !member.Type.Name.EndsWith("Exception", StringComparison.Ordinal);

    // Whether a member still exists is found out when a method that names it is compiled, before its first line runs. So a
    // callback that names one itself, or takes in the code of a method that does, fails outside its own `try`.
    public static IEnumerable<string> UseOutsideCatchAll(AssemblyScan scan) =>
        from callback in scan.Methods
        where callback.Type == MainType && Callbacks.Contains(callback.Name)
        from use in callback.Instructions.Select(i => i.Member)
        where use != null
        where use.Type.IsGame || use.Type.Assembly?.StartsWith("UnityEngine", StringComparison.Ordinal) == true
            || scan.Methods.Any(m => m.Type == use.Type.Name && m.Name == use.Name && !m.IsNeverInlined)
        select Describe(callback, use);

    // The compiler's own classes in it are iterators, which end with their pass, and lambdas.
    public static IEnumerable<string> StatesKeptByTradeWatch(AssemblyScan scan) => scan.Fields
        .Where(f => f.Owner.Split('+')[0] == TradeWatchType && !f.Owner.Contains('<') && MentionsState(f.Type))
        .Select(f => $"{f.Owner}.{f.Name}");

    private static bool MentionsState(TypeUse type) =>
        type.IsGame && type.Name.EndsWith("State", StringComparison.Ordinal) || type.Arguments.Any(MentionsState);

    public static IEnumerable<string> GameUsesNotAllowed(AssemblyScan scan, IReadOnlyCollection<AllowlistEntry> allowlist)
    {
        var listed = allowlist.Select(e => e.Name).ToHashSet();
        var members = GameMembers(scan).ToList();
        foreach (var member in members)
        {
            if (!listed.Contains(member.FullName) && !listed.Contains(member.Signature)) yield return member.Signature;
        }
        foreach (var type in TypesToList(scan))
        {
            if (!listed.Contains(type)) yield return type;
        }
        foreach (var overloads in members.GroupBy(m => m.FullName).Where(g => g.Count() > 1 && listed.Contains(g.Key)))
        {
            yield return $"{overloads.Key} is one line for several overloads: list each with its parameter types";
        }
    }

    public static IEnumerable<string> UnusedEntries(AssemblyScan scan, IReadOnlyCollection<AllowlistEntry> allowlist)
    {
        var used = GameMembers(scan).SelectMany(m => new[] { m.FullName, m.Signature })
            .Concat(TypesToList(scan)).ToHashSet();
        return allowlist.Select(e => e.Name).Where(n => !used.Contains(n));
    }

    public static IEnumerable<string> EntriesOutOfOrder(IReadOnlyCollection<AllowlistEntry> allowlist) => allowlist
        .Zip(allowlist.Skip(1), (a, b) => (Before: a.Name, b.Name))
        .Where(p => string.CompareOrdinal(p.Before, p.Name) >= 0)
        .Select(p => p.Before == p.Name ? $"{p.Name} is listed twice" : $"{p.Name} belongs before {p.Before}");

    private static IEnumerable<MemberUse> GameMembers(AssemblyScan scan) =>
        scan.Members.Where(m => m.Type.IsGame).DistinctBy(m => m.Signature);

    // Those with no member in use, those the mod casts to or tests for, and those its own types
    // derive from: a cast or a subclass opens a way to members of another type.
    private static IEnumerable<string> TypesToList(AssemblyScan scan) => scan.Types.Where(t => t.IsGame).Select(t => t.Name)
        .Except(GameMembers(scan).Select(m => m.Type.Name))
        .Union(scan.Parents.Where(t => t.IsGame).Select(t => t.Name))
        .Union(scan.Methods.SelectMany(m => m.Instructions)
            .Where(i => i.OpCode == OpCodes.Castclass || i.OpCode == OpCodes.Isinst || i.OpCode == OpCodes.Unbox || i.OpCode == OpCodes.Unbox_Any)
            .Select(i => (TypeUse)i.Operand!).Where(t => t.IsGame).Select(t => t.Name));

    public static IEnumerable<string> AssembliesNotAllowed(AssemblyScan scan) =>
        scan.Assemblies.Where(a => !AllowedAssemblies.Contains(a));

    public static IEnumerable<string> LibraryMembersNotAllowed(AssemblyScan scan) => scan.Members
        .Where(m => IsLibrary(m.Type.Assembly) && !AllowedLibraryMembers.Contains(m.FullName))
        .Select(m => m.Signature);

    private static bool IsLibrary(string? assembly) => assembly != null
        && (assembly.StartsWith("Unity", StringComparison.Ordinal) || assembly == "Newtonsoft.Json");

    public static IEnumerable<string> ForbiddenReferences(AssemblyScan scan) => scan.Types
        .Where(t => ForbiddenTypes.Any(f => t.Name.StartsWith(f, StringComparison.Ordinal))).Select(t => t.Name)
        .Concat(scan.Members.Where(m => ForbiddenMembers.Contains(m.Name)
            || (m.Type.Name == "System.Environment" && m.FullName != AllowedEnvironmentMember)).Select(m => m.Signature));

    // All of System.Threading, except what `lock`, events and counters compile to: threads, wait
    // handles and everything else that can wait.
    public static IEnumerable<string> ThreadsOutsideWriter(AssemblyScan scan) => Uses(scan,
        (i, method) => method.OutermostType != WriterType && i.Member is { } m
            && m.Type.Name.StartsWith("System.Threading.", StringComparison.Ordinal)
            && m.Type.Name != "System.Threading.Interlocked"
            && m.FullName is not ("System.Threading.Monitor.Enter" or "System.Threading.Monitor.Exit"));

    public static IEnumerable<string> CreatedElsewhere(AssemblyScan scan) => Uses(scan,
        (i, method) => i.Member is { Name: ".ctor" } m && m.Type.Assembly == null
            && Creators.TryGetValue(m.Type.Name, out var creators) && !creators.Contains(method.OutermostType));

    // TIGameState.ToString asks for the fleet's name, which can store one in the save, and shows
    // names that the player does not know. The compiler calls it for `"fleet " + fleet`.
    // `constrained.` with a type of its own marks a value: an enum, a number or a struct. A generic
    // struct such as KeyValuePair makes text from what it holds, so its type arguments count.
    public static IEnumerable<string> TextFromObjects(AssemblyScan scan)
    {
        foreach (var method in scan.Methods.Where(m => !IsAnonymousToString(m)))
        {
            // Core names its own records, which are objects. But whatever the rest of the mod gives it as a T can be of the game.
            var ofParameter = method.Instructions.Any(i => i is { OpCode.Name: "constrained." or "box", Operand: TypeUse { MentionsTypeParameter: true } });
            var isCore = IsCore(method);
            for (var i = 0; i < method.Instructions.Count; i++)
            {
                if (method.Instructions[i].Member is not { } member) continue;
                var ofValue = i > 0 && method.Instructions[i - 1] is { OpCode.Name: "constrained.", Operand: TypeUse { MentionsTypeParameter: false } value }
                    && !value.Arguments.Any(a => a.MentionsGame || a.MentionsObject);
                var ofObject = member.FullName == "System.Object.ToString" && !ofValue;
                var takesObject = TextTypes.Contains(member.Type.Name) && TextMembers.Contains(member.Name)
                    && member.Parameters is { } p && p.Split(", ").Any(t => t is "Object" or "Object[]" || t.Contains('!'));
                var labels = member.FullName == CoreSpace + "Label.Of"; // Puts its `object id` into text.
                if (isCore && !ofParameter && !member.TypeArguments.Any(a => a.MentionsTypeParameter)) continue;
                if (ofObject || takesObject || labels) yield return Describe(method, member);
            }
        }
    }

    // The compiler writes one for every anonymous type, used or not. A call to it is still found.
    private static bool IsAnonymousToString(MethodCode method) =>
        method.Name == "ToString" && method.Type.StartsWith("<>f__AnonymousType", StringComparison.Ordinal);

    // An address of a field can be written through, so taking one counts as a write. The compiler
    // also takes it for `field.ToString()` on an enum or number, which cannot write.
    public static IEnumerable<string> GameFieldWrites(AssemblyScan scan)
    {
        foreach (var method in scan.Methods)
        {
            var code = method.Instructions;
            for (var i = 0; i < code.Count; i++)
            {
                if (code[i].Member is not { Type.IsGame: true, Parameters: null } field) continue;
                var toText = i + 2 < code.Count && code[i + 1].OpCode == OpCodes.Constrained
                    && code[i + 2].Member?.FullName == "System.Object.ToString";
                if (code[i].OpCode == OpCodes.Stfld || code[i].OpCode == OpCodes.Stsfld
                    || ((code[i].OpCode == OpCodes.Ldflda || code[i].OpCode == OpCodes.Ldsflda) && !toText))
                {
                    yield return Describe(method, field);
                }
            }
        }
    }

    public static IEnumerable<string> GameCollectionChanges(AssemblyScan scan) =>
        CollectionChangesIn(scan).Where(u => !OwnCollections.Contains(u));

    // In Core only what mentions a type parameter counts: its other collections hold its own types.
    private static IEnumerable<string> CollectionChangesIn(AssemblyScan scan) => Uses(scan, (i, method) =>
        i.Member is { Parameters: not null } m && !m.Type.IsGame
            && (CollectionChanges.Contains(m.Name)
                    && (m.Type.MentionsTypeParameter
                        || !IsCore(method) && (m.Type.MentionsGame || m.Type.MentionsObject || UntypedCollections.Contains(m.Type.Name)))
                || ArrayChanges.Contains(m.Name) && m.Type.Name == "System.Array"
                    && (m.TypeArguments.Any(a => a.MentionsTypeParameter)
                        || !IsCore(method) && (m.TypeArguments.IsEmpty || m.TypeArguments.Any(a => a.MentionsGame || a.MentionsObject)))))
        // An array of more than one dimension has methods of its own instead of `stelem` and `ldelema`.
        .Concat(Uses(scan, (i, method) => i.Member is { Type.Name: "[]", Name: "Set" or "Address" } m
            && (m.Type.MentionsTypeParameter || !IsCore(method) && (m.Type.MentionsGame || m.Type.MentionsObject))))
        .Concat(scan.Methods.Where(StoresIntoArray).Select(m => m.FullName + ": array element"));

    // True unless every store belongs to an initializer: `new[] { a, b }` compiles to newarr, then
    // `dup, index, value, stelem` for each item. An element's address allows a store too,
    // except where the next instruction only reads: `spends[i].Value` takes the address of a double?.
    private static bool StoresIntoArray(MethodCode method)
    {
        var code = method.Instructions;
        bool Counts(Instruction i) => !IsCore(method) || i.Operand is TypeUse { MentionsTypeParameter: true };
        bool IsStore(Instruction i) => i.OpCode.Name!.StartsWith("stelem", StringComparison.Ordinal) && Counts(i);
        var stores = code.Count(IsStore);
        var items = Enumerable.Range(1, Math.Max(0, code.Count - 2)).Count(i => code[i].OpCode == OpCodes.Dup
            && (code[i - 1].OpCode == OpCodes.Newarr && Counts(code[i - 1]) || IsStore(code[i - 1]))
            && code[i + 1].OpCode.Name!.StartsWith("ldc.i4", StringComparison.Ordinal));
        return stores > items || Enumerable.Range(0, code.Count).Any(i => code[i].OpCode == OpCodes.Ldelema && Counts(code[i])
            && code[i + 1].OpCode != OpCodes.Ldfld && code[i + 1].Member?.Type.Name != "System.Nullable`1");
    }

    // An exception that nothing needs would permit the next use unseen.
    public static IEnumerable<string> UnusedExceptions(AssemblyScan scan)
    {
        var reflection = scan.Methods.Where(m => m.OutermostType == RepairType)
            .SelectMany(m => m.Instructions).Select(i => i.Member?.Signature).ToHashSet();
        var lookups = scan.Methods.Where(m => m.OutermostType == PrivateStateType)
            .SelectMany(m => Enumerable.Range(0, m.Instructions.Count).Select(i => LookupAt(m, i))).ToHashSet();
        return OwnCollections.Except(CollectionChangesIn(scan))
            .Concat(RepairReflection.Where(r => !reflection.Contains(r)).Select(r => RepairType + ": " + r))
            .Concat(ApprovedReads.Where(a => !lookups.Contains(a.Name)).Select(a => a.ToString()));
    }

    public static IEnumerable<string> NativeCode(AssemblyScan scan) => scan.NativeMethods
        .Concat(scan.Methods.Where(m => m.Instructions.Any(i => i.OpCode == OpCodes.Calli)).Select(m => m.FullName + ": calli"));

    public static IEnumerable<string> FileAccessOutsideWriter(AssemblyScan scan) => Uses(scan,
        (i, method) => method.OutermostType != WriterType && i.Member is { } m && IsFileAccess(m));

    public static IEnumerable<string> ReflectionNotAllowed(AssemblyScan scan)
    {
        foreach (var method in scan.Methods)
        {
            for (var i = 0; i < method.Instructions.Count; i++)
            {
                if (method.Instructions[i].Member is not { } member || !IsReflection(member)) continue;
                if (method.OutermostType == RepairType && RepairReflection.Contains(member.Signature)) continue;
                if (!IsApprovedRead(method, i)) yield return Describe(method, member);
            }
        }
    }

    private static bool IsReflection(MemberUse member) => !HarmlessReflection.Contains(member.FullName)
        && (DelegateReflection.Contains(member.FullName)
            || (member.Type.Assembly != null && ReflectionTypes.Any(t => member.Type.Name.StartsWith(t, StringComparison.Ordinal))));

    private static bool IsApprovedRead(MethodCode method, int call)
    {
        if (method.OutermostType != PrivateStateType) return false;
        if (method.Instructions[call].Member?.FullName == "System.Reflection.FieldInfo.GetValue") return true;
        return LookupAt(method, call) is { } name && ApprovedReads.Any(a => a.Name == name || a.Name.StartsWith(name + ".", StringComparison.Ordinal));
    }

    // The full name that a lookup asks for, or null when the code around it does not fix the name.
    private static string? LookupAt(MethodCode method, int call)
    {
        var code = method.Instructions;
        if (call < 4 || code[call].Member is not { Type.Name: "System.Type", Parameters: "String, BindingFlags" } lookup
            || lookup.Name is not ("GetField" or "GetMethod" or "GetNestedType") || !method.RunsStraight(call - 3, call)
            || code[call - 2].Operand is not string name || !code[call - 1].OpCode.Name!.StartsWith("ldc.i4", StringComparison.Ordinal))
        {
            return null;
        }
        var owner = code[call - 3].Member?.FullName switch
        {
            "System.Type.GetTypeFromHandle" => code[call - 4].Operand is TypeUse { IsGame: true } type ? type.Name : null,
            "System.Type.GetNestedType" => LookupAt(method, call - 3),
            _ => null,
        };
        return owner == null ? null : owner + (lookup.Name == "GetNestedType" ? "+" : ".") + name;
    }

    // An object of the game that left PrivateState could be changed where no rule knows what it is.
    // The ways out: a result, a parameter that can carry something back, a field, and a call to the
    // rest of the mod. A nested type would add its own, so only the compiler may make one.
    public static IEnumerable<string> PrivateStateHandedOut(AssemblyScan scan) => scan.Methods
        .Where(m => m.Type == PrivateStateType && !m.IsPrivate)
        .SelectMany(m => m.ParameterTypes.Where(p => !p.IsGame || !Questions.Contains(p.ShortName))
            .Select(p => $"{m.FullName} takes {p.ShortName}")
            .Concat(Answers.Contains(m.Returns.ShortName) ? [] : [$"{m.FullName} returns {m.Returns.ShortName}"]))
        .Concat(scan.OwnTypes.Where(t => t.StartsWith(PrivateStateType + "+", StringComparison.Ordinal)
            && !t.StartsWith(PrivateStateType + "+<", StringComparison.Ordinal)))
        .Concat(Uses(scan, (i, method) => i.Member is { Parameters: null } field
            && field.Type.Name == PrivateStateType && method.OutermostType != PrivateStateType))
        .Concat(Uses(scan, (i, method) => method.OutermostType == PrivateStateType && i.Member is { } m
            && scan.OwnTypes.Contains(m.Type.Name) && m.Type.Name.Split('+')[0] != PrivateStateType));

    // `Found(<lookup>, "Type.Field")` logs that text when a game update has removed the field.
    public static IEnumerable<string> LookupsWithAnotherName(AssemblyScan scan) =>
        from method in scan.Methods
        where method.OutermostType == PrivateStateType
        from i in Enumerable.Range(0, method.Instructions.Count)
        where method.Instructions[i].Member is { Name: "GetField" or "GetMethod" }
        let read = LookupAt(method, i)
        where read != null
        let logged = method.Instructions.Skip(i + 1).Select(next => next.Operand).OfType<string>().FirstOrDefault()
        where logged == null || !logged.Contains('.') || !read.EndsWith("." + logged, StringComparison.Ordinal)
        select $"{read} is logged as {logged ?? "nothing"}";

    // A reason can end in "(Class.Check, Class.Other, called in Class.Method)". A call in a lambda or
    // an iterator of the method counts. Whether its result is used is not visible here.
    public static IEnumerable<string> ChecksNotCalled(AssemblyScan scan, IEnumerable<AllowlistEntry> allowlist) =>
        from entry in allowlist
        from Match named in Regex.Matches(entry.Reason, @"\(([^()]*), called in ([^()]*)\)")
        let place = named.Groups[2].Value
        let calls = scan.Methods.Where(m => IsPartOf(m, place)).SelectMany(m => m.Instructions)
            .Select(i => i.Member).Where(m => m is { Parameters: not null }).Select(m => m!.FullName).ToHashSet()
        from check in named.Groups[1].Value.Split(", ")
        where !calls.Contains("TerraInvictaAdvisor." + check)
        select $"{entry.Name}: {check}, called in {place}";

    private static bool IsPartOf(MethodCode method, string place) =>
        method.FullName == "TerraInvictaAdvisor." + place
        || place.Split('.') is [var type, var name] && method.OutermostType == "TerraInvictaAdvisor." + type
            && method.FullName.Contains($"<{name}>", StringComparison.Ordinal);

    // GetMonthlyIncome(resource, true, true) returns the cached income. Any other arguments can make
    // the game recalculate it and raise an event. A branch to the first `true` is harmless: it can
    // only choose the resource, because both constants still follow.
    public static IEnumerable<string> IncomeRecalculations(AssemblyScan scan)
    {
        foreach (var method in scan.Methods)
        {
            for (var i = 0; i < method.Instructions.Count; i++)
            {
                if (method.Instructions[i].Member is not { Type.IsGame: true, Name: "GetMonthlyIncome" } member) continue;
                var cached = method.Instructions[i].OpCode.FlowControl == FlowControl.Call && i >= 2 && method.RunsStraight(i - 1, i)
                    && method.Instructions[i - 1].OpCode == OpCodes.Ldc_I4_1
                    && method.Instructions[i - 2].OpCode == OpCodes.Ldc_I4_1;
                if (!cached) yield return Describe(method, member);
            }
        }
    }

    private static IEnumerable<string> Uses(AssemblyScan scan, Func<Instruction, MethodCode, bool> matches) =>
        from method in scan.Methods
        from instruction in method.Instructions
        where matches(instruction, method)
        select Describe(method, instruction.Member!);

    private static string Describe(MethodCode method, MemberUse member) => $"{method.FullName}: {member.FullName}";
}
