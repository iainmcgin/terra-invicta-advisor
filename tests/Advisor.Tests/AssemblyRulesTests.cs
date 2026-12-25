using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace TerraInvictaAdvisor.Tests;

// The first half applies the rules to the mod that ./build.sh built. The second half applies each
// rule to a small assembly that breaks it, so a rule that stops working fails here too.
public class AssemblyRulesTests
{
    private static readonly string Root = Repository.Root;
    private static readonly string AllowlistPath = Path.Combine(Root, "contract", "game-api-allowlist.txt");
    private static readonly Lazy<AssemblyScan> Mod = new(() => new AssemblyScan(File.ReadAllBytes(Repository.BuiltMod())));

    private static List<AllowlistEntry> Allowlist() => AllowlistEntry.Parse(File.ReadLines(AllowlistPath));

    private static void AssertNone(IEnumerable<string> violations, string rule)
    {
        var found = violations.Distinct().Order(StringComparer.Ordinal).ToList();
        Assert.True(found.Count == 0, $"{rule}\nFound:\n  {string.Join("\n  ", found)}");
    }

    // The mod.

    [Fact]
    public void Every_game_member_is_allowlisted() => AssertNone(
        AssemblyRules.GameUsesNotAllowed(Mod.Value, Allowlist()),
        """
        The mod must never change the campaign, so it may use only game members that someone has checked.
        Do not just paste these names into contract/game-api-allowlist.txt. For each one:
          1. Run tools/writes.py on it. Check its overrides and changes to collections by hand (tools/README.md).
          2. Check that it cannot draw a random number.
          3. If it writes only caches, or docs/visibility.md accepts the write, add a line whose reason says so.
        Otherwise do not use the member.
        """);

    [Fact]
    public void Allowlist_has_no_unused_entries() => AssertNone(
        AssemblyRules.UnusedEntries(Mod.Value, Allowlist()),
        """
        A line in contract/game-api-allowlist.txt permits a member before anyone checks the code that uses it.
        The mod does not use these. Remove the lines, or correct a name that is misspelled.
        """);

    [Fact]
    public void Every_entry_has_a_reason() => AssertNone(
        Allowlist().Where(e => e.Reason.Length == 0).Select(e => e.Name),
        "The reason in contract/game-api-allowlist.txt records why a member is safe to call. Say what tools/writes.py found.");

    [Fact]
    public void Allowlist_is_sorted_and_has_no_duplicates() => AssertNone(
        AssemblyRules.EntriesOutOfOrder(Allowlist()),
        "Sort contract/game-api-allowlist.txt by byte value (LC_ALL=C sort -u), so that a review shows only real changes.");

    [Fact]
    public void Only_known_assemblies_are_referenced() => AssertNone(
        AssemblyRules.AssembliesNotAllowed(Mod.Value),
        """
        A new assembly brings members that no rule here covers, and one the game does not ship fails to load.
        Do without it. If that is impossible, decide what the mod may use from it and add a rule first.
        """);

    [Fact]
    public void Only_known_library_members_are_used() => AssertNone(
        AssemblyRules.LibraryMembersNotAllowed(Mod.Value),
        """
        Unity, Unity Mod Manager and Newtonsoft.Json can change the scene, read input, write files and fill objects.
        Add a member to AllowedLibraryMembers only after checking in its documentation that it does none of these.
        """);

    [Fact]
    public void No_forbidden_references() => AssertNone(
        AssemblyRules.ForbiddenReferences(Mod.Value),
        """
        The mod has no network, processes, patches, input, thread pool, synchronization context or random draws,
        never sets intel or resolves a mission, and asks nothing of Environment. There is no exception to add: remove the use.
        """);

    [Fact]
    public void Only_the_snapshot_writer_uses_threads_or_waits() => AssertNone(
        AssemblyRules.ThreadsOutsideWriter(Mod.Value),
        """
        Game objects may be read on the main thread only, and sleeping or waiting there stops the game.
        Do the work in a step of a pass. SnapshotWriter has the only thread, and gets finished documents.
        """);

    [Fact]
    public void Writers_and_repairs_are_made_in_one_place() => AssertNone(
        AssemblyRules.CreatedElsewhere(Mod.Value),
        """
        Only Main may create a SnapshotWriter, for the mod's own folder: elsewhere it could write to any folder.
        Only JsonText may create a DocumentRepair, which changes the object it is given. Use the existing one.
        """);

    [Fact]
    public void Objects_are_not_turned_into_text() => AssertNone(
        AssemblyRules.TextFromObjects(Mod.Value),
        """
        The text of a game object names it: that can store a fleet name in the save, and shows names the player does
        not know. The DLL does not say what the object is, so this also rejects text from the mod's own types, from
        a StringBuilder and from exceptions. Put strings together with +, from typed values such as a name.
        """);

    [Fact]
    public void No_game_field_is_written() => AssertNone(
        AssemblyRules.GameFieldWrites(Mod.Value),
        """
        Writing a game field changes the campaign. Taking a field's address (ref, out, or a method call on a struct
        field) counts, because it allows a write: copy the value to a local first.
        """);

    [Fact]
    public void No_game_collection_is_changed() => AssertNone(
        AssemblyRules.GameCollectionChanges(Mod.Value),
        """
        Many game members return the game's own list or array, so changing one can change the campaign. The rule does not
        follow where an array came from: it rejects sorting even a copy, and any store into an array other than in
        `new[] { ... }`. Sort with OrderBy and collect into a List of the mod's own types.
        Add to OwnCollections only a method that made the collection itself.
        It does not see a change to a collection of plain values, such as a List<string>, that belongs to the game. So look
        for that by hand when you add a member that returns one to the allowlist.
        """);

    [Fact]
    public void Every_exception_is_needed() => AssertNone(
        AssemblyRules.UnusedExceptions(Mod.Value),
        "These exceptions in AssemblyRules permit something that the mod no longer does. Remove them.");

    [Fact]
    public void Income_is_read_from_the_cache() => AssertNone(
        AssemblyRules.IncomeRecalculations(Mod.Value),
        """
        GetMonthlyIncome is safe only as GetMonthlyIncome(resource, true, true), with literal arguments. Otherwise the
        game recalculates the income and can raise an event. See "Reads that write" in docs/visibility.md.
        """);

    [Fact]
    public void No_DllImport() => AssertNone(
        AssemblyRules.NativeCode(Mod.Value),
        "Native code and calls through pointers can do anything, unseen by the other rules. Remove the use.");

    [Fact]
    public void Private_state_only_gives_answers() => AssertNone(
        AssemblyRules.PrivateStateHandedOut(Mod.Value),
        """
        PrivateState reads the game's own objects, and whoever gets one could change it.
        Answer the question there, such as "is this key stored", and return a bool or a number. It may not have nested
        types, call the rest of the mod, or take a list or a delegate, because each is a way out.
        """);

    [Fact]
    public void Reflection_is_only_used_as_approved() => AssertNone(
        AssemblyRules.ReflectionNotAllowed(Mod.Value),
        """
        Reflection and dynamic reach members that the allowlist check cannot see. Use a normal reference, so that the
        allowlist covers it. If every normal way to a value writes, read the private field in PrivateState, with its
        type and name as constants, and add it to ApprovedReads with the reason. DocumentRepair may use what it needs on the mod's own documents.
        """);

    [Fact]
    public void Only_the_snapshot_writer_touches_files() => AssertNone(
        AssemblyRules.FileAccessOutsideWriter(Mod.Value),
        """
        The mod may write its four files and nothing else, least of all in the game's or the saves' folder.
        Give the content to SnapshotWriter instead.
        """);

    [Fact]
    public void The_checks_that_reasons_name_are_called()
    {
        Assert.Contains(Allowlist(), e => e.Reason.Contains(", called in "));
        AssertNone(
            AssemblyRules.ChecksNotCalled(Mod.Value, Allowlist()),
            """
            contract/game-api-allowlist.txt says that this check is called in this method, and keeps a member from
            changing the campaign. No such call is in the DLL. If the check moved, correct the reason. If it is gone,
            the member may not be called. This test sees only that the call exists, not what is done with its result.
            """);
    }

    // The bits of FactionResource: Money, Influence, Boost, MissionControl and the seven space resources.
    // An odds call can refresh each of these for the player, and that puts the spend slider back to 0.
    // Operations, Research and Projects are not among them, and Research is never clean.
    [Fact]
    public void Odds_wait_for_every_total_that_they_can_refresh()
    {
        using var pe = new PEReader(File.OpenRead(Repository.BuiltMod()));
        var metadata = pe.GetMetadataReader();
        var totals = metadata.FieldDefinitions.Select(metadata.GetFieldDefinition).Single(f =>
            metadata.GetString(f.Name) == "Totals"
            && metadata.GetString(metadata.GetTypeDefinition(f.GetDeclaringType()).Name) == "OddsState");
        var value = metadata.GetBlobReader(metadata.GetConstant(totals.GetDefaultValue()).Value).ReadInt32();
        Assert.Equal([1, 2, 6, 7, 8, 9, 10, 11, 12, 13, 14], Enumerable.Range(0, 32).Where(bit => (value >> bit & 1) == 1));
    }

    [Fact]
    public void A_missing_private_field_is_logged_by_its_own_name() => AssertNone(
        AssemblyRules.LookupsWithAnotherName(Mod.Value),
        """
        PrivateState must pass each lookup to Found with the text "Type.Field" of the same field. After a game update
        the log then says which field is gone.
        """);

    [Fact]
    public void The_trade_watch_keeps_no_object_that_leads_to_a_faction() => AssertNone(
        AssemblyRules.StatesKeptByTradeWatch(Mod.Value),
        """
        TradeWatch lives as long as its session. A game object that it keeps when another save is loaded keeps the old
        factions in memory. WorkerGate waits until they are gone, so the mod could stay paused until the game is
        restarted. Keep the ID, and look the object up.
        """);

    [Fact]
    public void A_callback_catches_also_that_a_member_is_gone() => AssertNone(
        AssemblyRules.UseOutsideCatchAll(Mod.Value),
        """
        A game update can remove a member. The method that names it then fails as a whole, before its `try`. Name it in a
        method of its own that has [MethodImpl(MethodImplOptions.NoInlining)], and call that one in the callback's `try`.
        """);

    // The rules.

    private const string Game = """
        using System.Collections.Generic;
        public class Box<T> { public T Item; public T Read() { return Item; } }
        public class Other { }
        public interface INamed { string Name { get; } }
        namespace PavonisInteractive.TerraInvicta
        {
            public class TIFactionState : INamed
            {
                public int money;
                public System.DayOfWeek mood;
                public Kind kind;
                public static int count;
                public List<TIFactionState> allies = new List<TIFactionState>();
                public string Name { get; set; }
                public static TIFactionState[] All = new TIFactionState[0];
                public void SetIntel(int level) { }
                public int Get(int a) { return a; }
                public int Get(string a) { return 0; }
                public float GetMonthlyIncome(int resource, bool cached, bool quiet) { return 0; }
            }
            public enum Kind { Human, Alien }
            public class TISpaceFleetState { private object displayNameByFaction = null; private object other = null; }
            namespace Tasks { public class AICouncilorMissionPlanner { } }
        }
        """;

    private static readonly MetadataReference[] Framework =
        ((string)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")!).Split(Path.PathSeparator)
        .Where(p => Path.GetFileName(p).StartsWith("System.", StringComparison.Ordinal)
            || Path.GetFileName(p) is "Microsoft.CSharp.dll" or "Microsoft.Win32.Registry.dll" or "Microsoft.Win32.Primitives.dll")
        .Select(p => (MetadataReference)MetadataReference.CreateFromFile(p)).ToArray();

    private static readonly byte[] GameAssembly = Compile("Assembly-CSharp", Game, Framework);

    // In the C# version of the mod, because newer ones compile some text differently, and optimized, as build.sh does.
    private static byte[] Compile(string name, string source, IEnumerable<MetadataReference> references,
        LanguageVersion version = LanguageVersion.CSharp6)
    {
        var compilation = CSharpCompilation.Create(name,
            [CSharpSyntaxTree.ParseText(source, new CSharpParseOptions(version))], references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true, optimizationLevel: OptimizationLevel.Release));
        using var output = new MemoryStream();
        var result = compilation.Emit(output);
        Assert.True(result.Success, string.Join("\n", result.Diagnostics));
        return output.ToArray();
    }

    // `members` go into a class that is a stand-in for one of the mod's own, and `others` beside it.
    private static AssemblyScan Scan(string members, string type = "Sample", string space = "TerraInvictaAdvisor", string others = "",
        LanguageVersion version = LanguageVersion.CSharp6) =>
        new(Compile("Sample", $$"""
            using System;
            using System.Collections;
            using System.Collections.Generic;
            using System.IO;
            using System.Linq;
            using System.Reflection;
            using System.Text;
            using PavonisInteractive.TerraInvicta;
            namespace {{space}} { public static unsafe class {{type}} { {{members}} } }
            {{others}}
            """, Framework.Append(MetadataReference.CreateFromImage(GameAssembly)), version));

    private const string FactionPrefix = "PavonisInteractive.TerraInvicta.TIFactionState";

    private static List<string> NotAllowed(string members, params string[] allowlist) =>
        AssemblyRules.GameUsesNotAllowed(Scan(members), AllowlistEntry.Parse(allowlist)).ToList();

    [Theory]
    [InlineData("static void OnUpdate() { try { Use(TIFactionState.count); } catch { } }", 2)]
    [InlineData("static void OnUpdate() { try { Use(1); } catch { } }", 1)]
    [InlineData("static void OnUpdate() { try { Kept(); } catch { } }", 0)]
    [InlineData("static void OnUpdate() { try { PrivateState.Read(); } catch { } }", 1)]
    [InlineData("static void OnUpdate() { try { new Reader(); } catch { } }", 1)]
    [InlineData("static void OnUpdate() { try { PrivateState.Kept(); } catch { } }", 0)]
    [InlineData("static void Other() { Use(TIFactionState.count); }", 0)]
    public void A_callback_that_can_fail_outside_its_catch_is_found(string callback, int violations) => Assert.Equal(violations,
        AssemblyRules.UseOutsideCatchAll(Scan(callback + """
             static void Use(int money) { }
            [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
            static void Kept() { Use(TIFactionState.count); }
            """, "Main", others: """
            namespace TerraInvictaAdvisor
            {
                static class PrivateState
                {
                    public static int Read() { return TIFactionState.count; }
                    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
                    public static int Kept() { return TIFactionState.count; }
                }
                class Reader { public int Money = TIFactionState.count; }
            }
            """)).Count());

    [Fact]
    public void A_game_object_that_the_trade_watch_keeps_is_found()
    {
        const string Code = """
            static int id; static Kind kind; static TIFactionState now;
            class Open { public List<TIFactionState> Allies; }
            static IEnumerator<int> M(TIFactionState f) { yield return f.money; }
            """;
        Assert.Equal(["TerraInvictaAdvisor.TradeWatch.now", "TerraInvictaAdvisor.TradeWatch+Open.Allies"],
            AssemblyRules.StatesKeptByTradeWatch(Scan(Code, "TradeWatch")));
        Assert.Empty(AssemblyRules.StatesKeptByTradeWatch(Scan(Code)));
    }

    [Theory]
    [InlineData("static void M(TIFactionState f) { f.SetIntel(1); }", FactionPrefix + ".SetIntel(Int32)")]
    [InlineData("static int M(TIFactionState f) { return f.money; }", FactionPrefix + ".money")]
    [InlineData("static Action<int> M(TIFactionState f) { return f.SetIntel; }", FactionPrefix + ".SetIntel(Int32)")]
    [InlineData("static object M() { return new Other(); }", "Other..ctor()")]
    [InlineData("static bool M(object o) { return o is Other; }", "Other")]
    [InlineData("static object M() { return new List<Other>(); }", "Other")]
    [InlineData("static string M(TIFactionState f) { return ((INamed)f).Name; }", "INamed.get_Name()")]
    [InlineData("static int M(Box<int> b) { return b.Read(); }", "Box`1.Read()")]
    [InlineData("static IEnumerator<int> M(TIFactionState f) { yield return f.money; }", FactionPrefix + ".money")]
    public void A_game_member_that_is_not_listed_is_found(string code, string expected) =>
        Assert.Contains(expected, NotAllowed(code));

    [Fact]
    public void A_listed_getter_does_not_permit_the_setter() => Assert.Equal(
        [FactionPrefix + ".set_Name(String)"],
        NotAllowed("""static void M(TIFactionState f) { if (f.Name == null) f.Name = ""; }""", FactionPrefix + ".get_Name  # reads"));

    [Theory]
    [InlineData("static object M(object o) { return (TIFactionState)o; }")]
    [InlineData("static bool M(object o) { return o is TIFactionState; }")]
    [InlineData("class Own : TIFactionState { }")]
    public void A_cast_or_subclass_needs_a_line_for_the_type(string code)
    {
        const string Reads = "static int R(TIFactionState f) { return f.money; } ";
        string[] members = [FactionPrefix + ".money  # reads", FactionPrefix + "..ctor  # creates"];
        Assert.Equal([FactionPrefix], NotAllowed(Reads + code, members));
        Assert.Empty(NotAllowed(Reads + code, [.. members, FactionPrefix + "  # tested for"]));
        Assert.Empty(NotAllowed(Reads, members));
    }

    [Fact]
    public void A_listed_overload_does_not_permit_another() => Assert.Equal(
        [FactionPrefix + ".Get(String)"],
        NotAllowed("""static int M(TIFactionState f) { return f.Get(1) + f.Get(""); }""", FactionPrefix + ".Get(Int32)  # reads"));

    [Fact]
    public void One_line_cannot_cover_two_overloads() => Assert.Contains("several overloads", Assert.Single(
        NotAllowed("""static int M(TIFactionState f) { return f.Get(1) + f.Get(""); }""", FactionPrefix + ".Get  # reads")));

    [Fact]
    public void An_unused_entry_is_found() => Assert.Equal(
        [FactionPrefix + ".SetIntel"],
        AssemblyRules.UnusedEntries(Scan("static int M(TIFactionState f) { return f.money; }"),
            AllowlistEntry.Parse([FactionPrefix + ".SetIntel  # no", FactionPrefix + ".money  # reads"])));

    [Theory]
    [InlineData("static object M() { return new System.Net.Sockets.TcpClient(); }", "System.Net.Sockets.TcpClient")]
    [InlineData("static object M() { return new Random(); }", "System.Random")]
    [InlineData("static void M() { TIFactionState.All.AsParallel().ForAll(f => { }); }", "System.Linq.ParallelEnumerable")]
    [InlineData("""static void M() { System.Diagnostics.Process.Start("x"); }""", "System.Diagnostics.Process")]
    [InlineData("static void M(TIFactionState f) { f.SetIntel(1); }", FactionPrefix + ".SetIntel(Int32)")]
    public void A_forbidden_reference_is_found(string code, string expected) =>
        Assert.Contains(expected, AssemblyRules.ForbiddenReferences(Scan(code)));

    // A class of the framework whose name starts so, or for a library outside it, a class of that name.
    private static AssemblyScan ScanWithType(string prefix)
    {
        const string Use = "class C { object M() { return typeof(global::NAME); } }";
        if (!prefix.StartsWith("System.", StringComparison.Ordinal) && !prefix.StartsWith("Microsoft.", StringComparison.Ordinal))
        {
            var (space, name) = prefix.LastIndexOf('.') is var dot and >= 0 ? (prefix[..dot], prefix[(dot + 1)..]) : ("", prefix);
            var type = $"public class {name} {{ }}";
            var library = Compile("Library", space == "" ? type : $"namespace {space} {{ {type} }}", Framework);
            return new AssemblyScan(Compile("Sample", Use.Replace("NAME", prefix), Framework.Append(MetadataReference.CreateFromImage(library))));
        }
        var found = FrameworkTypes.Value.FirstOrDefault(t => t.StartsWith(prefix, StringComparison.Ordinal));
        Assert.True(found != null, $"No type of the framework starts with {prefix}. Is it misspelled?");
        return new AssemblyScan(Compile("Sample", Use.Replace("NAME", found), Framework));
    }

    private static readonly Lazy<string[]> FrameworkTypes = new(() => CSharpCompilation.Create("All", [], Framework)
        .References.OfType<PortableExecutableReference>()
        .Where(r => Path.GetDirectoryName(r.FilePath) == Path.GetDirectoryName(typeof(object).Assembly.Location))
        .SelectMany(r => Assembly.Load(AssemblyName.GetAssemblyName(r.FilePath!)).GetExportedTypes())
        .Where(t => !t.IsNested && !t.IsGenericType && !t.IsDefined(typeof(ObsoleteAttribute), false))
        .Select(t => t.FullName!).Order(StringComparer.Ordinal).ToArray());

    [Fact]
    public void Every_forbidden_type_is_found() => Assert.All(AssemblyRules.ForbiddenTypes, prefix =>
        Assert.StartsWith(prefix, Assert.Single(AssemblyRules.ForbiddenReferences(ScanWithType(prefix)))));

    [Fact]
    public void Every_forbidden_member_is_found() => Assert.All(AssemblyRules.ForbiddenMembers, name =>
        Assert.Equal([$"X.{name}()"], AssemblyRules.ForbiddenReferences(new AssemblyScan(Compile("Sample",
            $"class C {{ void M() {{ X.{name}(); }} }}",
            Framework.Append(MetadataReference.CreateFromImage(
                Compile("Library", $"public class X {{ public static void {name}() {{ }} }}", Framework))))))));

    [Fact]
    public void Environment_is_forbidden_except_for_what_iterators_need()
    {
        Assert.Equal(["System.Environment.Exit(Int32)"], AssemblyRules.ForbiddenReferences(Scan("static void M() { Environment.Exit(1); }")));
        Assert.Empty(AssemblyRules.ForbiddenReferences(Scan("static IEnumerable<int> M() { yield return 1; }")));
    }

    [Theory]
    [InlineData("static object M() { return new System.Threading.Thread(() => { }); }", 2)]
    [InlineData("static void M() { System.Threading.Thread.Sleep(1); }", 1)]
    [InlineData("static void M(System.Threading.ManualResetEvent e) { e.WaitOne(); }", 1)]
    [InlineData("static void M(IAsyncResult r) { r.AsyncWaitHandle.WaitOne(); }", 1)]
    [InlineData("static void M(System.Threading.WaitHandle[] h) { System.Threading.WaitHandle.WaitAll(h); }", 1)]
    [InlineData("static void M(System.Threading.SemaphoreSlim s) { s.Wait(); }", 1)]
    [InlineData("static void M(object gate) { System.Threading.Monitor.Wait(gate); }", 1)]
    public void A_thread_or_a_wait_is_allowed_in_the_writer_only(string code, int uses)
    {
        Assert.Equal(uses, AssemblyRules.ThreadsOutsideWriter(Scan(code)).Count());
        Assert.Empty(AssemblyRules.ThreadsOutsideWriter(Scan(code, "SnapshotWriter", "TerraInvictaAdvisor.Core")));
    }

    [Fact]
    public void A_lock_or_an_event_is_not_a_wait() => Assert.Empty(AssemblyRules.ThreadsOutsideWriter(
        Scan("static event Action E; static void M(object gate) { lock (gate) { E += () => { }; } }")));

    [Theory]
    [InlineData("SnapshotWriter", "Main", "TerraInvictaAdvisor")]
    [InlineData("DocumentRepair", "JsonText", "TerraInvictaAdvisor.Core")]
    public void A_guarded_class_is_created_in_one_place_only(string guarded, string type, string space)
    {
        var code = $"static object M() {{ return new TerraInvictaAdvisor.Core.{guarded}(); }}";
        var others = $"namespace TerraInvictaAdvisor.Core {{ public class {guarded} {{ }} }}";
        Assert.Single(AssemblyRules.CreatedElsewhere(Scan(code, others: others)));
        Assert.Empty(AssemblyRules.CreatedElsewhere(Scan(code, type, space, others)));
    }

    [Theory]
    [InlineData("""static string M(TISpaceFleetState f) { return "fleet " + f; }""")]
    // `$"fleet {f}"` as a string is a call to string.Format in the mod. Here it would use a type that only newer
    // frameworks have.
    [InlineData("""static FormattableString M(TISpaceFleetState f) { return $"fleet {f}"; }""")]
    [InlineData("""static string M(TISpaceFleetState f) { return string.Format("{0}", f); }""")]
    [InlineData("static string M(TISpaceFleetState f) { return f.ToString(); }")]
    [InlineData("static Func<string> M(TISpaceFleetState f) { return f.ToString; }")]
    [InlineData("static string M<T>(T f) { return f.ToString(); }")]
    [InlineData("static string M(TISpaceFleetState f) { return string.Concat((object)f); }")]
    [InlineData("""static string M(List<TISpaceFleetState> f) { return string.Join(", ", f); }""")]
    [InlineData("static string M(List<TISpaceFleetState> f) { return string.Concat(f); }")]
    [InlineData("static object M(StringBuilder b, TISpaceFleetState f) { return b.Append(f); }")]
    [InlineData("""static object M(StringBuilder b, TISpaceFleetState f) { return b.AppendFormat("{0}", f); }""")]
    [InlineData("static string M(TISpaceFleetState f) { return Convert.ToString(f); }")]
    [InlineData("static void M(StringWriter w, TISpaceFleetState f) { w.Write(f); }")]
    [InlineData("""static string M(KeyValuePair<TISpaceFleetState, int> pair) { return "pair " + pair; }""")]
    [InlineData("static string M(KeyValuePair<TISpaceFleetState, int> pair) { return pair.ToString(); }")]
    [InlineData("static string M(KeyValuePair<int, KeyValuePair<TISpaceFleetState, int>> pair) { return pair.ToString(); }")]
    [InlineData("static string M(KeyValuePair<object, int> pair) { return pair.ToString(); }")]
    [InlineData("static string M(TISpaceFleetState f) { return new { f }.ToString(); }")]
    [InlineData("""static string M(TISpaceFleetState f) { return "fleet " + new { f }; }""")]
    public void Text_from_an_object_is_found(string code) => Assert.Single(AssemblyRules.TextFromObjects(Scan(code)));

    [Theory]
    [InlineData("""static string M(TIFactionState f) { return "faction " + f.Name + f.money; }""")]
    [InlineData("static string M(TIFactionState f) { return f.mood.ToString(); }")]
    [InlineData("static string M(TIFactionState f) { return f.kind.ToString(); }")]
    [InlineData("static string M(KeyValuePair<string, int> pair) { return pair.ToString(); }")]
    [InlineData("static object M(TISpaceFleetState f) { return new { f }; }")]
    [InlineData("""static string M(List<string> names) { return string.Join(", ", names); }""")]
    [InlineData("""static object M(StringBuilder b, TIFactionState f) { return b.Append(f.Name); }""")]
    public void Text_from_typed_values_is_allowed(string code) => Assert.Empty(AssemblyRules.TextFromObjects(Scan(code)));

    [Fact]
    public void A_label_is_made_in_Core_only()
    {
        const string Code = """static string M(TISpaceFleetState f) { return TerraInvictaAdvisor.Core.Label.Of("fleet", f, null); }""";
        const string Label = "namespace TerraInvictaAdvisor.Core { static class Label { internal static string Of(string k, object id, string n) { return k; } } }";
        Assert.Single(AssemblyRules.TextFromObjects(Scan(Code, others: Label)));
        Assert.Empty(AssemblyRules.TextFromObjects(Scan(Code, "RecordReads", "TerraInvictaAdvisor.Core", Label)));
    }

    [Fact]
    public void Core_may_name_its_own_records() => Assert.Empty(AssemblyRules.TextFromObjects(
        Scan("static string M(object record) { return record + \"\"; }", "RecordReads", "TerraInvictaAdvisor.Core")));

    [Theory]
    [InlineData("static string M<T>(T x) { return \"\" + x; }", 1)]
    [InlineData("static string M<T>(T x) { return x + \" b\"; }", 1)]
    [InlineData("static string M<T>(T x) where T : class { return x.ToString(); }", 1)]
    [InlineData("static string M<T>(T x) { return string.Format(\"{0}\", x); }", 1)]
    [InlineData("static string M<T>(IEnumerable<T> x) { return string.Join(\", \", x); }", 1)]
    [InlineData("class Held<T> { T item; string M() { return \"\" + item; } }", 1)]
    [InlineData("static bool M<T>(T x) { return x == null; }", 0)]
    [InlineData("static string M<T>(T x, int n) { return \"n \" + n; }", 0)]
    public void Core_makes_no_text_from_a_type_parameter(string code, int violations) => Assert.Equal(violations,
        AssemblyRules.TextFromObjects(Scan(code, "Records", "TerraInvictaAdvisor.Core")).Count());

    [Fact]
    public void A_stopwatch_is_not_a_process() => Assert.Empty(
        AssemblyRules.ForbiddenReferences(Scan("static object M() { return System.Diagnostics.Stopwatch.StartNew(); }")));

    [Fact]
    public void A_new_assembly_is_found() => Assert.Contains(
        "System.Net.Sockets",
        AssemblyRules.AssembliesNotAllowed(Scan("static object M() { return new System.Net.Sockets.TcpClient(); }")));

    [Fact]
    public void A_new_library_member_is_found()
    {
        var unity = Compile("UnityEngine.CoreModule",
            "namespace UnityEngine { public class Object { public static void Destroy(Object o) { } } }", Framework);
        var mod = new AssemblyScan(Compile("Sample", "class C { void M() { UnityEngine.Object.Destroy(null); } }",
            Framework.Append(MetadataReference.CreateFromImage(unity))));
        Assert.Equal(["UnityEngine.Object.Destroy(Object)"], AssemblyRules.LibraryMembersNotAllowed(mod));
    }

    [Theory]
    [InlineData("static void M(TIFactionState f) { f.money = 1; }")]
    [InlineData("static void M() { TIFactionState.count = 1; }")]
    [InlineData("static void M(TIFactionState f) { int.TryParse(\"1\", out f.money); }")]
    [InlineData("static void M(Box<int> b) { b.Item = 1; }")]
    [InlineData("static Action M(TIFactionState f) { return () => f.money++; }")]
    public void A_write_to_a_game_field_is_found(string code) => Assert.Single(AssemblyRules.GameFieldWrites(Scan(code)));

    [Theory]
    [InlineData("static int M(TIFactionState f) { return f.money; }")]
    [InlineData("static string M(TIFactionState f) { return f.mood.ToString(); }")]
    public void A_read_of_a_game_field_is_not_a_write(string code) =>
        Assert.Empty(AssemblyRules.GameFieldWrites(Scan(code)));

    [Theory]
    [InlineData("static void M(TIFactionState f) { f.allies.Clear(); }")]
    [InlineData("static void M(Dictionary<TIFactionState, string> names, TIFactionState f) { names[f] = \"\"; }")]
    [InlineData("static void M<T>(List<T> items) { items.Clear(); }")]
    [InlineData("static void M(TIFactionState f) { ((IList)f.allies).Clear(); }")]
    [InlineData("static void M() { ((IList<object>)TIFactionState.All)[0] = null; }")]
    [InlineData("static void M() { ICollection<object> all = TIFactionState.All; all.Clear(); }")]
    [InlineData("static void M(TIFactionState f) { ((ICollection)f.allies).CopyTo(TIFactionState.All, 0); }")]
    [InlineData("static void M() { Array.Sort(TIFactionState.All, (a, b) => a.money - b.money); }")]
    [InlineData("static void M() { Array.Sort((TIFactionState[])TIFactionState.All.Clone()); }")]
    [InlineData("static void M() { Array.Reverse(TIFactionState.All); }")]
    [InlineData("static void M() { Array.Sort((object[])TIFactionState.All); }")]
    [InlineData("static void M() { Array.Sort((object[])TIFactionState.All, (a, b) => 0); }")]
    [InlineData("static void M() { Array.Reverse((object[])TIFactionState.All); }")]
    [InlineData("static void M() { Array.Clear(TIFactionState.All, 0, 1); }")]
    [InlineData("static void M(Array from) { Array.Copy(from, TIFactionState.All, 1); }")]
    [InlineData("static void M() { TIFactionState.All.SetValue(null, 0); }")]
    [InlineData("static void M() { TIFactionState.All[0] = null; }")]
    [InlineData("static void M(TIFactionState[,] grid) { grid[0, 1] = null; }")]
    [InlineData("static void M(TIFactionState[,] grid) { Set(out grid[0, 1]); } static void Set(out TIFactionState f) { f = null; }")]
    [InlineData("static void M(LinkedList<TIFactionState> all, TIFactionState f) { all.AddAfter(all.First, f); }")]
    [InlineData("static void M(LinkedList<TIFactionState> all, TIFactionState f) { all.AddBefore(all.First, f); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentDictionary<int, TIFactionState> all) { TIFactionState f; all.TryRemove(1, out f); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentDictionary<int, TIFactionState> all) { all.TryAdd(1, null); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentDictionary<int, TIFactionState> all) { all.TryUpdate(1, null, null); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentDictionary<int, TIFactionState> all) { all.GetOrAdd(1, i => null); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentDictionary<int, TIFactionState> all) { all.AddOrUpdate(1, i => null, (i, f) => f); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentQueue<TIFactionState> all) { TIFactionState f; all.TryDequeue(out f); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentStack<TIFactionState> all) { TIFactionState f; all.TryPop(out f); }")]
    [InlineData("static void M(System.Collections.Concurrent.ConcurrentBag<TIFactionState> all) { TIFactionState f; all.TryTake(out f); }")]
    [InlineData("static void M(Queue all) { all.Dequeue(); }")]
    [InlineData("static void M(Stack all) { all.Pop(); }")]
    [InlineData("static void M(SortedList all) { all.SetByIndex(0, null); }")]
    [InlineData("static void M(TIFactionState f) { var own = new[] { f }; TIFactionState.All[0] = f; }")]
    [InlineData("static void M() { TIFactionState f; Set(out TIFactionState.All[0]); } static void Set(out TIFactionState f) { f = null; }")]
    public void A_change_to_a_collection_of_game_objects_is_found(string code) =>
        Assert.Single(AssemblyRules.GameCollectionChanges(Scan(code)));

    [Theory]
    [InlineData("static object M(TIFactionState f) { return new[] { f, f == null ? null : f.allies[0] }; }")]
    [InlineData("static object M(TIFactionState f) { return new object[] { new[] { f }, 1, f.Name }; }")]
    [InlineData("static double M(double?[] spends) { return spends[0].Value; }")]
    [InlineData("static TIFactionState M(TIFactionState[,] grid) { return grid[0, 1]; }")]
    [InlineData("static void M(int[,] grid) { grid[0, 1] = 1; }")]
    [InlineData("static object M() { return TIFactionState.All.Clone(); }")]
    [InlineData("static object M() { return TIFactionState.All.OrderBy(f => f.money).ToList(); }")]
    [InlineData("static void M(List<string> names, TIFactionState f) { names.Add(f.Name); }")]
    [InlineData("static void M(string[] names) { Array.Sort(names); }")]
    public void Own_lists_and_array_initializers_are_allowed(string code) =>
        Assert.Empty(AssemblyRules.GameCollectionChanges(Scan(code)));

    // The rest of the mod can pass Core a collection of the game.
    [Theory]
    [InlineData("static void M<K, V>(IDictionary<K, V> items) { items.Clear(); }", 1)]
    [InlineData("static void M<T>(List<T> items) { items.Clear(); }", 1)]
    [InlineData("static void M<T>(ICollection<KeyValuePair<T, int>> items) { items.Clear(); }", 1)]
    [InlineData("static Action M<T>(List<T> items) { return items.Clear; }", 1)]
    [InlineData("static void M<T>(T[] items) { Array.Reverse(items); }", 1)]
    [InlineData("static void M<T>(T[] items) { items[0] = default(T); }", 1)]
    [InlineData("static void M<T>(T[] items) { Set(out items[0]); } static void Set<T>(out T item) { item = default(T); }", 1)]
    [InlineData("class Held<T> { List<T> items; void M() { items.Clear(); } }", 1)]
    [InlineData("static void M<T>(T[,] items, T item) { items[0, 1] = item; }", 1)]
    [InlineData("static object M<T>(T a, T b) { return new[] { a, b }; }", 0)]
    [InlineData("static T M<T>(IReadOnlyList<T> items) { return items[0]; }", 0)]
    [InlineData("static void M(List<string> own, int[] counts) { own.Clear(); counts[0] = 1; Array.Sort(counts); }", 0)]
    public void Core_may_change_only_collections_of_known_types(string code, int violations) => Assert.Equal(violations,
        AssemblyRules.GameCollectionChanges(Scan(code, "Records", "TerraInvictaAdvisor.Core")).Count());

    [Fact]
    public void An_exception_that_nothing_needs_is_found()
    {
        var unused = AssemblyRules.UnusedExceptions(Scan("")).ToList();
        Assert.Contains(unused, u => u.StartsWith("TerraInvictaAdvisor.Collectors.AllCouncilors", StringComparison.Ordinal));
        Assert.Contains(unused, u => u.Contains("SetValue"));
        Assert.Contains(unused, u => u.Contains("displayNameByFaction"));
        Assert.DoesNotContain(AssemblyRules.UnusedExceptions(Scan(Fleets(), "PrivateState")), u => u.Contains("displayNameByFaction"));
    }

    [Theory]
    [InlineData("A.b", "A.c", 0)]
    [InlineData("A.c", "A.b", 1)]
    [InlineData("A.b", "A.b", 1)]
    public void Entries_out_of_order_are_found(string first, string second, int problems) => Assert.Equal(problems,
        AssemblyRules.EntriesOutOfOrder(AllowlistEntry.Parse([first + "  # why", second + "  # why"])).Count());

    [Theory]
    [InlineData("1, true, true", 0)]
    [InlineData("f.money == 1 ? 1 : 2, true, true", 0)]
    [InlineData("1, true, false", 1)]
    [InlineData("1, false, true", 1)]
    [InlineData("1, f.money == 1 || f.money == 2, true", 1)]
    [InlineData("1, true, f.money == 1 || f.money == 2", 1)]
    public void Only_a_cached_income_is_allowed(string arguments, int violations) => Assert.Equal(violations,
        AssemblyRules.IncomeRecalculations(Scan(
            $"static float M(TIFactionState f) {{ return f.GetMonthlyIncome({arguments}); }}")).Count());

    [Theory]
    [InlineData("""[System.Runtime.InteropServices.DllImport("x")] static extern void M();""")]
    [InlineData("static void M(delegate*<void> f) { f(); }")]
    public void Native_code_is_found(string code) => Assert.Single(
        AssemblyRules.NativeCode(Scan(code, version: LanguageVersion.Latest)));

    // What PrivateState does, with one part to replace.
    private static string Fleets(string field = "\"displayNameByFaction\"", string type = "TISpaceFleetState", string use = "GetValue(fleet) == null") => $$"""
        private static readonly FieldInfo FleetNames = typeof({{type}}).GetField({{field}}, BindingFlags.Instance | BindingFlags.NonPublic);
        internal static bool HasFleetName(TISpaceFleetState fleet) { return FleetNames.{{use}}; }
        """;

    private const string Planner = "typeof(PavonisInteractive.TerraInvicta.Tasks.AICouncilorMissionPlanner)";

    [Theory]
    [InlineData(Planner + """.GetNestedType("<>c", BindingFlags.NonPublic).GetField("<>9__97_0", BindingFlags.NonPublic)""", true)]
    [InlineData(Planner + """.GetNestedType("<>c", BindingFlags.NonPublic).GetMethod("<PlanMissions>b__97_0", BindingFlags.NonPublic)""", true)]
    [InlineData(Planner + """.GetNestedType("<>c", BindingFlags.NonPublic).GetField("<>9__98_0", BindingFlags.NonPublic)""", false)]
    [InlineData(Planner + """.GetNestedType("Other", BindingFlags.NonPublic).GetField("<>9__97_0", BindingFlags.NonPublic)""", false)]
    [InlineData(Planner + """.GetField("<>9__97_0", BindingFlags.NonPublic)""", false)]
    [InlineData("typeof(TISpaceFleetState).GetField(\"displayNameByFaction\", BindingFlags.NonPublic)", true)]
    [InlineData("typeof(TISpaceFleetState).GetField(name, BindingFlags.NonPublic)", false)]
    [InlineData("typeof(TISpaceFleetState).GetField(\"displayName\" + name, BindingFlags.NonPublic)", false)]
    [InlineData("typeof(TISpaceFleetState).GetField(name == null ? \"other\" : \"displayNameByFaction\", BindingFlags.NonPublic)", false)]
    [InlineData("owner.GetField(\"displayNameByFaction\", BindingFlags.NonPublic)", false)]
    [InlineData("(name == null ? owner : typeof(TISpaceFleetState)).GetField(\"displayNameByFaction\", BindingFlags.NonPublic)", false)]
    [InlineData("typeof(TISpaceFleetState).GetFields()", false)]
    public void A_private_field_is_found_by_constant_names_only(string lookup, bool allowed)
    {
        var code = $"static object M(Type owner, string name) {{ return {lookup}; }}";
        Assert.Equal(allowed, !AssemblyRules.ReflectionNotAllowed(Scan(code, "PrivateState")).Any());
        Assert.NotEmpty(AssemblyRules.ReflectionNotAllowed(Scan(code)));
    }

    [Theory]
    [InlineData("internal static bool M() { return true; }", 0)]
    [InlineData("internal static int M() { return 1; }", 0)]
    [InlineData("internal static Func<bool> M() { return () => true; }", 0)]
    [InlineData("internal static Func<IReadOnlyList<TIFactionState>> M() { return () => TIFactionState.All; }", 0)]
    [InlineData("private static List<TIFactionState> M() { return null; }", 0)]
    [InlineData("internal static List<TIFactionState> M() { return null; }", 1)]
    [InlineData("internal static object M() { return null; }", 1)]
    [InlineData("internal static Func<TIFactionState[]> M() { return () => TIFactionState.All; }", 1)]
    [InlineData("internal static bool M(TISpaceFleetState f) { return true; }", 0)]
    [InlineData("private static bool M(object o) { return true; }", 0)]
    [InlineData("internal static bool M(out object names) { names = null; return true; }", 1)]
    [InlineData("internal static bool M(ref TIFactionState f) { return true; }", 1)]
    [InlineData("internal static bool M(object o) { return true; }", 1)]
    [InlineData("internal static void M(Action<object> use) { use(TIFactionState.All); }", 1)]
    [InlineData("internal static void M(List<object> into) { into.Add(TIFactionState.All); }", 1)]
    [InlineData("internal static void M<T>(T into) { }", 1)]
    [InlineData("internal static class Inner { }", 1)]
    [InlineData("internal struct Inner { internal static object Kept; }", 1)]
    [InlineData("internal delegate void Inner(object o);", 1)]
    [InlineData("private static void M() { Keeper.Kept = TIFactionState.All; }", 1)]
    [InlineData("private static void M() { Keeper.Keep(TIFactionState.All); }", 1)]
    [InlineData("internal static object Names;", 1)]
    public void Only_answers_leave_PrivateState(string code, int violations) => Assert.Equal(violations,
        AssemblyRules.PrivateStateHandedOut(Scan(code, "PrivateState", others: code.Contains("Names;")
            ? "class Other2 { object M() { return TerraInvictaAdvisor.PrivateState.Names; } }"
            : "static class Keeper { internal static object Kept; internal static void Keep(object o) { } }")).Count());

    [Theory]
    [InlineData("TISpaceFleetState.displayNameByFaction", 0)]
    [InlineData("TISpaceFleetState.other", 1)]
    [InlineData("TIFactionState.displayNameByFaction", 1)]
    [InlineData("displayNameByFaction", 1)]
    public void A_lookup_that_is_logged_under_another_name_is_found(string logged, int violations) => Assert.Equal(violations,
        AssemblyRules.LookupsWithAnotherName(Scan($$"""
            static FieldInfo F = Found(typeof(TISpaceFleetState).GetField("displayNameByFaction", BindingFlags.NonPublic), "{{logged}}");
            static FieldInfo Found(FieldInfo f, string name) { return f; }
            """, "PrivateState")).Count());

    [Theory]
    [InlineData("static int M(TIFactionState f) { return Check() ? f.money : 0; }", 0)]
    [InlineData("static Func<int> M(TIFactionState f) { return () => Check() ? f.money : 0; }", 0)]
    [InlineData("static Func<bool> M() { return Check; }", 0)]
    [InlineData("static IEnumerator<int> M(TIFactionState f) { if (Check()) yield return f.money; }", 0)]
    [InlineData("static int M(TIFactionState f) { return f.money; }", 1)]
    [InlineData("static int M(TIFactionState f) { return f.money; } static bool Other() { return Check(); }", 1)]
    public void A_check_that_a_reason_names_must_be_called_there(string code, int violations) => Assert.Equal(violations,
        AssemblyRules.ChecksNotCalled(Scan(code + " static bool Check() { return true; }"),
            [new AllowlistEntry("A.b", "read only when ready (Sample.Check, called in Sample.M); no random draw")]).Count());

    [Fact]
    public void A_change_through_a_private_read_is_found() => Assert.Single(AssemblyRules.GameCollectionChanges(Scan(
        "static void M(FieldInfo f, object o) { ((Dictionary<TIFactionState, string>)f.GetValue(o)).Clear(); }", "PrivateState")));

    [Fact]
    public void Any_other_reflection_is_found()
    {
        string[] broken =
        [
            Fleets(field: "\"other\""),
            Fleets(type: "TIFactionState"),
            Fleets(use: "GetRawConstantValue() == null"),
            "static object M(Type t) { return t.GetMethods()[0].Invoke(null, null); }",
            "static object M(object o) { return System.ComponentModel.TypeDescriptor.GetProperties(o); }",
            "static object M(AppDomain d) { return d.GetAssemblies(); }",
            "static object M() { System.Linq.Expressions.Expression<Func<int>> e = () => 1; return e.Compile(); }",
            "static int M(ref object o) { return System.Runtime.CompilerServices.Unsafe.As<object, int>(ref o); }",
            "static object M(object o, MemberInfo[] m, object[] v) { return System.Runtime.Serialization.FormatterServices.PopulateObjectMembers(o, m, v); }",
            "static object M(Delegate d) { return d.DynamicInvoke(); }",
            "static object M(Delegate d) { return d.Method; }",
            Fleets() + "static void M(object o) { FleetNames.SetValue(o, null); }",
            "static object M(MethodInfo m) { return m.Invoke(null, null); }",
            """static object M(Type t) { return t.GetMethod("SetIntel"); }""",
            "static object M(Type t) { return Activator.CreateInstance(t); }",
            """static object M(Type t) { return Delegate.CreateDelegate(t, t, "SetIntel"); }""",
            "static void M(dynamic f) { f.SetIntel(1); }",
        ];
        Assert.All(broken, code => Assert.NotEmpty(AssemblyRules.ReflectionNotAllowed(Scan(code, "PrivateState"))));
        Assert.Empty(AssemblyRules.ReflectionNotAllowed(Scan(Fleets(), "PrivateState")));
        Assert.NotEmpty(AssemblyRules.ReflectionNotAllowed(Scan("static object M(FieldInfo f) { return f.GetValue(null); }")));

        var found = string.Join("\n", broken.SelectMany(code => AssemblyRules.ReflectionNotAllowed(Scan(code, "PrivateState"))));
        Assert.All(AssemblyRules.ReflectionTypes.Concat(AssemblyRules.DelegateReflection), name => Assert.Contains(": " + name, found));
    }

    [Theory]
    [InlineData("static void M(PropertyInfo p, object o) { p.SetValue(o, null, null); }", true)]
    [InlineData("static object M(MethodInfo m) { return m.Invoke(null, null); }", false)]
    public void The_repair_has_only_the_reflection_it_needs(string code, bool allowed)
    {
        Assert.Equal(allowed, !AssemblyRules.ReflectionNotAllowed(Scan(code, "DocumentRepair", "TerraInvictaAdvisor.Core")).Any());
        Assert.NotEmpty(AssemblyRules.ReflectionNotAllowed(Scan(code)));
    }

    [Theory]
    [InlineData("""static void M() { File.WriteAllText("x", ""); }""")]
    [InlineData("""static object M() { return new FileStream("x", FileMode.Create); }""")]
    [InlineData("static Action<string> M() { return File.Delete; }")]
    public void File_access_is_found_outside_the_writer_only(string code)
    {
        Assert.Single(AssemblyRules.FileAccessOutsideWriter(Scan(code)));
        Assert.Empty(AssemblyRules.FileAccessOutsideWriter(Scan(code, "SnapshotWriter", "TerraInvictaAdvisor.Core")));
    }

    [Fact]
    public void An_entry_without_a_reason_is_read_as_such() => Assert.Equal(
        [new AllowlistEntry("A.b", ""), new AllowlistEntry("A.c", "why # more")],
        AllowlistEntry.Parse(["# comment", "", "A.b", "A.c  # why # more"]));
}
