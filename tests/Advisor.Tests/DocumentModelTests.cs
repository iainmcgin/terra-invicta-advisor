using System.Reflection;
using System.Runtime.CompilerServices;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

// DocumentRepair changes whatever a document holds. These types cannot hold a game object.
public class DocumentModelTests
{
    [Fact]
    public void Documents_hold_only_values_text_and_records_of_the_model() =>
        Assert.Empty(Loose(typeof(SnapshotDoc)).Concat(Loose(typeof(OddsDoc))).Concat(Loose(typeof(ScreenDoc))).Concat(Loose(typeof(LogDoc))));

    private sealed class LooseDoc
    {
        public string? Text { get; set; }
        public object? Any { get; set; }
        public System.Collections.IList? Untyped { get; set; }
        public IEnumerable<string>? Interface { get; set; }
        public List<object>? Items { get; set; }
        public Dictionary<string, Exception>? Map { get; set; }
    }

    [Fact]
    public void A_property_that_could_hold_anything_is_found() => Assert.Equal(
        ["LooseDoc.Any", "LooseDoc.Untyped", "LooseDoc.Interface", "LooseDoc.Items", "LooseDoc.Map"], Loose(typeof(LooseDoc)));

    // The rules on text do not cover Core, so a game object must not get into it unnoticed.
    [Fact]
    public void Core_takes_an_object_only_where_it_cannot_become_text() => Assert.Equal(
        [
            "CampaignIdentity.For", // Compares references.
            "DocumentRepair.Repair", // AssemblyRules.CreatedElsewhere: only JsonText has one.
            "Label.Of", // AssemblyRules.TextFromObjects: not to be called outside Core.
            "OddsSchedule.Due", // Compares references.
            "PassRunner.Tick", // Asks only Equals of the identity, and does not look at what a step gives.
            "Reads.Moves", // Does not look at what a step gives.
            "StepTimes.Watch", // Does not look at what a step gives.
        ],
        TakingObjects(typeof(SnapshotDoc).Assembly.GetTypes()));

    private sealed class Taker
    {
        public Taker(object any) => Take(any);
        internal static void Take(object any) => Hidden(any);
        private static void Hidden(object any) => _ = any;
        public static void Typed(string text) => _ = text;
        internal static void TakeAll(IEnumerable<object> all) => _ = all;
    }

    [Fact]
    public void A_constructor_or_method_that_takes_an_object_is_found() =>
        Assert.Equal(["Taker..ctor", "Taker.Take", "Taker.TakeAll"], TakingObjects([typeof(Taker)]));

    private static IEnumerable<string> TakingObjects(IEnumerable<Type> types) => types
        .Where(t => !t.IsNestedPrivate || t == typeof(Taker))
        .Where(t => !t.IsDefined(typeof(CompilerGeneratedAttribute), false))
        .SelectMany(t => t.GetMembers(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly))
        .OfType<MethodBase>()
        .Where(m => !m.IsPrivate && m.GetParameters().Any(p => MentionsObject(p.ParameterType)))
        .Select(m => $"{m.DeclaringType!.Name}.{m.Name}").Order(StringComparer.Ordinal);

    // Also in what a list or function holds, gives or takes.
    private static bool MentionsObject(Type type) => type == typeof(object)
        || type.HasElementType && MentionsObject(type.GetElementType()!)
        || type.IsGenericType && type.GetGenericArguments().Any(MentionsObject);

    private static List<string> Loose(Type document)
    {
        var loose = new List<string>();
        var seen = new HashSet<Type> { document };
        var waiting = new Queue<Type>(seen);
        while (waiting.TryDequeue(out var record))
        {
            foreach (var property in record.GetProperties())
            {
                foreach (var type in Parts(property.PropertyType))
                {
                    if (type.IsPrimitive || type.IsEnum || type == typeof(string)) continue;
                    // Sealed, so that a property cannot hold a subclass from elsewhere.
                    if (type.Assembly != typeof(SnapshotDoc).Assembly || !type.IsClass || !type.IsSealed)
                    {
                        loose.Add($"{record.Name}.{property.Name}");
                    }
                    else if (seen.Add(type))
                    {
                        waiting.Enqueue(type);
                    }
                }
            }
        }
        return loose;
    }

    // What a list, map or nullable value holds. Any other generic type counts as itself.
    private static IEnumerable<Type> Parts(Type type)
    {
        var generic = type.IsGenericType ? type.GetGenericTypeDefinition() : null;
        return generic == typeof(List<>) || generic == typeof(Dictionary<,>) || generic == typeof(Nullable<>)
            ? type.GetGenericArguments().SelectMany(Parts)
            : [type];
    }
}
