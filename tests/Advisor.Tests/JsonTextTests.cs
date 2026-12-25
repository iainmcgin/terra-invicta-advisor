using System.Collections;
using System.Globalization;
using System.Reflection;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

// Alone: one test sets JsonConvert.DefaultSettings, which holds for the whole process.
[CollectionDefinition(nameof(JsonTextTests), DisableParallelization = true)]
public class JsonTextCollection;

[Collection(nameof(JsonTextTests))]
public class JsonTextTests
{
    private static string Write(SnapshotDoc doc) => JsonText.Write(doc, doc.Errors);

    private static string Write(OddsDoc doc) => JsonText.Write(doc, doc.Errors);

    private static string Write(ScreenDoc doc) => JsonText.Write(doc, doc.Errors);

    private static string Write(LogDoc doc) => JsonText.Write(doc, doc.Errors);

    // Keeps "2027-03-15" a string, as it is in the file.
    private static JToken Parse(string json) =>
        JToken.ReadFrom(new JsonTextReader(new StringReader(json)) { DateParseHandling = DateParseHandling.None });

    [Fact]
    public void Sample_matches_schema()
    {
        Contract.AssertValidSnapshot(Write(Contract.FilledSnapshot()));
        Contract.AssertValidSnapshot(Write(Contract.SparseSnapshot()));
        Contract.AssertValidOdds(Write(Contract.FilledOdds()));
        Contract.AssertValidScreen(Write(Contract.FilledScreen()));
        Contract.AssertValidScreen(Write(Contract.SparseScreen()));
        Contract.AssertValidLog(Write(Contract.FilledLog()));
        Contract.AssertValidLog(Write(Contract.SparseLog()));
    }

    [Fact]
    public void Contract_samples_survive_a_round_trip()
    {
        var serializer = JsonSerializer.Create();

        var snapshot = Parse(Contract.Sample("snapshot.json"));
        var odds = Parse(Contract.Sample("odds.json"));
        var screen = Parse(Contract.Sample("screen.json"));
        var log = Parse(Contract.Sample("log.json"));

        Assert.Equal(snapshot.ToString(), Parse(Write(snapshot.ToObject<SnapshotDoc>(serializer)!)).ToString());
        Assert.Equal(odds.ToString(), Parse(Write(odds.ToObject<OddsDoc>(serializer)!)).ToString());
        Assert.Equal(screen.ToString(), Parse(Write(screen.ToObject<ScreenDoc>(serializer)!)).ToString());
        Assert.Equal(log.ToString(), Parse(Write(log.ToObject<LogDoc>(serializer)!)).ToString());
        Contract.AssertValidOdds(odds.ToString());
        Contract.AssertValidScreen(screen.ToString());
        Contract.AssertValidLog(log.ToString());
    }

    [Fact]
    public void Null_in_a_required_member_drops_only_that_record()
    {
        var doc = Contract.FilledSnapshot();
        doc.Nations.Add(new Nation { Id = 9 });
        doc.Nations.Add(new Nation { Name = "Japan", Id = 10, Wars = null!, Gdp = double.NaN });
        doc.Research.Techs.Add(new Tech { Name = "Tech C" });

        var json = Parse(Write(doc));

        Assert.Equal("South Korea", (string?)Assert.Single(json["nations"]!)["name"]);
        Assert.Single(json["research"]!["techs"]!);
        Assert.Equal(
            new[]
            {
                "nation 9 left out: name missing",
                "nation 10 (Japan) left out: gdp not a finite number, wars missing",
                "research, tech (Tech C) left out: data_name missing",
            },
            json["errors"]!.Values<string>());
    }

    [Fact]
    public void Broken_required_object_drops_its_parent()
    {
        var doc = Contract.FilledOdds();
        doc.Entries[0].Councilor.Name = null!;
        doc.NotComputed[0].Councilor = null!;

        var json = Parse(Write(doc));

        Assert.Single(json["entries"]!);
        Assert.Equal(3, json["not_computed"]!.Count());
        Assert.Equal(
            new[]
            {
                "mission GainInfluence (Control Nation) by councilor 6 on target 2 (South Korea) left out: councilor.name missing",
                "mission GainInfluence (Control Nation), spend level Zero left out: councilor missing",
            },
            json["errors"]!.Values<string>());
    }

    [Fact]
    public void Broken_nullable_object_becomes_null_and_unknown()
    {
        var doc = Contract.FilledSnapshot();
        doc.Nations[0].ExecutiveFaction.Name = null!;

        var json = Parse(Write(doc));

        var nation = Assert.Single(json["nations"]!);
        Assert.Equal(JTokenType.Null, nation["executive_faction"]!.Type);
        Assert.Contains("executive_faction", nation["unknown"]!.Values<string>());
        Assert.Equal("nation 2 (South Korea): executive_faction left out: name missing", (string?)Assert.Single(json["errors"]!));
    }

    // A null here would say "unowned" or "no contribution yet", and nothing beside it could say otherwise.
    [Fact]
    public void Broken_nullable_object_drops_a_record_that_has_no_unknown_list()
    {
        var doc = Contract.FilledSnapshot();
        doc.Nations[0].ControlPoints[0].Faction.Name = null!;
        doc.Research.Techs[0].Leader.Name = null!;

        var json = Parse(Write(doc));

        Assert.Empty(json["nations"]![0]!["control_points"]!);
        Assert.Empty(json["research"]!["techs"]!);
        Assert.Equal(
            new[]
            {
                "nation 2 (South Korea), control point MassMedia left out: faction.name missing",
                "research, tech TechA (Tech A) left out: leader.name missing",
            },
            json["errors"]!.Values<string>());
    }

    // What the player has selected is not known then. The rest of the screen is.
    [Fact]
    public void Broken_nullable_object_of_the_document_is_left_out_with_an_error()
    {
        var doc = Contract.FilledScreen();
        doc.OwnPanel.Name = null!;
        doc.Trade.Deal.Faction = null!;

        var json = Parse(Write(doc));

        Contract.AssertValidScreen(json.ToString());
        Assert.Equal(JTokenType.Null, json["own_panel"]!.Type);
        Assert.Null(json["trade"]);
        Assert.Equal("region", (string?)json["detail_panel"]!["kind"]);
        Assert.Equal(["document: own_panel left out: name missing", "document: trade left out: deal.faction missing"],
            json["errors"]!.Values<string>());
    }

    // No record in the model has such a number or map without an `unknown` list today.
    private sealed class PlainDoc
    {
        [JsonProperty("records")]
        public List<PlainRecord> Records { get; set; } = [];
    }

    private sealed class PlainRecord
    {
        [JsonProperty("number")]
        public double? Number { get; set; }

        [JsonProperty("map")]
        public Dictionary<string, double>? Map { get; set; }

        public override string ToString() => "record";
    }

    [Fact]
    public void Non_finite_nullable_number_drops_a_record_that_has_no_unknown_list()
    {
        var whole = new PlainRecord();
        var doc = new PlainDoc
        {
            Records =
            {
                new PlainRecord { Number = double.NaN },
                new PlainRecord { Map = new() { ["Money"] = double.NaN } },
                whole,
            },
        };
        var errors = new List<string>();

        new DocumentRepair(errors).Repair(doc);

        Assert.Same(whole, Assert.Single(doc.Records));
        Assert.Equal(new[] { "record left out: number not a finite number", "record left out: map.Money not a finite number" }, errors);
    }

    [Fact]
    public void Null_list_items_are_removed_with_one_error_per_list()
    {
        var doc = Contract.FilledSnapshot();
        doc.Nations.Insert(0, null!);
        doc.Nations.Add(null!);
        doc.Research.FinishedTechs.AddRange([null!, "TechC", null!]);
        doc.Errors.AddRange(["read failed", null!]);

        var json = Parse(Write(doc));

        Assert.Single(json["nations"]!);
        Assert.Equal(new[] { "TechB", "TechC" }, json["research"]!["finished_techs"]!.Values<string>());
        Assert.Equal(
            new[]
            {
                "read failed",
                "document: errors had an empty item",
                "document: nations had an empty item",
                "research: finished_techs had an empty item",
            },
            json["errors"]!.Values<string>());
    }

    [Fact]
    public void Global_json_settings_and_culture_have_no_effect()
    {
        var expected = Write(Contract.FilledSnapshot());
        var culture = (CultureInfo)CultureInfo.InvariantCulture.Clone();
        culture.NumberFormat.NumberDecimalSeparator = ",";
        culture.NumberFormat.NegativeSign = "~";
        var before = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = culture;
            JsonConvert.DefaultSettings = () => new JsonSerializerSettings
            {
                NullValueHandling = NullValueHandling.Ignore,
                Formatting = Formatting.Indented,
                TypeNameHandling = TypeNameHandling.All,
            };

            Assert.Equal(expected, Write(Contract.FilledSnapshot()));
        }
        finally
        {
            JsonConvert.DefaultSettings = null;
            CultureInfo.CurrentCulture = before;
        }
    }

    [Theory]
    [InlineData(double.NaN)]
    [InlineData(double.PositiveInfinity)]
    [InlineData(double.NegativeInfinity)]
    public void NaN_becomes_null_and_is_reported(double bad)
    {
        var doc = Contract.FilledSnapshot();
        doc.Fleets[0].DeltaVKps = bad;

        var json = Parse(Write(doc));

        Assert.Equal(JTokenType.Null, json["fleets"]![0]!["delta_v_kps"]!.Type);
        // Unlisted, the null would mean "none".
        Assert.Contains("delta_v_kps", json["fleets"]![0]!["unknown"]!.Values<string>());
        Assert.Equal("fleet 8 (First Fleet): delta_v_kps was not a finite number", (string?)Assert.Single(json["errors"]!));
    }

    [Fact]
    public void NaN_in_a_map_removes_the_key_and_is_reported()
    {
        var doc = Contract.FilledSnapshot();
        doc.Factions[0].Resources["Money"] = double.NaN;
        doc.Nations[0].PublicOpinion["Undecided"] = double.NaN;

        var json = Parse(Write(doc));

        var faction = json["factions"]![0]!;
        Assert.Equal("""{"Boost":2.0}""", faction["resources"]!.ToString(Formatting.None));
        Assert.Contains("resources.Money", faction["unknown"]!.Values<string>());
        Assert.Contains("public_opinion.Undecided", json["nations"]![0]!["unknown"]!.Values<string>());
        Assert.Equal(
            new[]
            {
                "faction 1 (The Resistance): resources.Money was not a finite number",
                "nation 2 (South Korea): public_opinion.Undecided was not a finite number",
            },
            json["errors"]!.Values<string>());
    }

    [Fact]
    public void NaN_in_a_required_field_drops_only_that_record()
    {
        var doc = Contract.FilledSnapshot();
        doc.Nations.Insert(0, new Nation { Id = 9, Name = "Japan", Gdp = double.NaN, Unrest = double.NaN, MilitaryTech = double.NaN });
        doc.Research.Techs[0].Cost = double.PositiveInfinity;

        var json = Parse(Write(doc));

        Assert.Equal("South Korea", (string?)Assert.Single(json["nations"]!)["name"]);
        Assert.Empty(json["research"]!["techs"]!);
        Assert.Equal(
            new[]
            {
                "nation 9 (Japan) left out: gdp not a finite number, unrest not a finite number",
                "research, tech TechA (Tech A) left out: cost not a finite number",
            },
            json["errors"]!.Values<string>());
    }

    [Fact]
    public void NaN_chance_is_left_out_of_its_entry()
    {
        var doc = Contract.FilledOdds();
        doc.Entries[0].Chances.RemoveAll(c => c.WorkedOut);
        doc.Entries[0].Chances[1].Value = double.NaN;

        var json = Parse(Write(doc));

        Assert.Equal(0.12, (double)Assert.Single(json["entries"]![0]!["chances"]!)["chance"]!);
        Assert.Equal(
            "mission GainInfluence (Control Nation) by councilor 6 (Ann) on target 2 (South Korea), spend 16 left out: chance not a finite number",
            (string?)Assert.Single(json["errors"]!));
    }

    [Fact]
    public void Already_unknown_field_is_not_listed_twice()
    {
        var doc = Contract.FilledSnapshot();
        doc.Fleets[0].DeltaVKps = double.NaN;
        doc.Fleets[0].Unknown = ["delta_v_kps"];

        Write(doc);

        Assert.Equal(new[] { "delta_v_kps" }, doc.Fleets[0].Unknown);
    }

    // The sweeps find what to break by reflection, so a field added later is covered too.
    [Fact]
    public void Any_single_non_finite_number_leaves_a_valid_file_and_one_error()
    {
        Assert.InRange(Numbers(Contract.FilledSnapshot()).Count(), 26, 1000);
        Assert.Equal(10, Numbers(Contract.FilledOdds()).Count());
        Sweep(Numbers);
    }

    [Fact]
    public void Any_single_null_leaves_a_valid_file_or_stops_only_for_the_document_itself()
    {
        Assert.InRange(Nulls(Contract.FilledSnapshot()).Count(), 80, 1000);
        Assert.InRange(Nulls(Contract.FilledOdds()).Count(), 30, 1000);
        Sweep(Nulls);
    }

    private static IEnumerable<Break> Numbers(object doc) => Breaks(doc).Where(b => b.IsNumber);

    private static IEnumerable<Break> Nulls(object doc) => Breaks(doc).Where(b => !b.IsNumber);

    private static void Sweep(Func<object, IEnumerable<Break>> find)
    {
        SweepOne(Contract.FilledSnapshot, Write, doc => doc.Errors, Contract.AssertValidSnapshot, find);
        SweepOne(Contract.FilledOdds, Write, doc => doc.Errors, Contract.AssertValidOdds, find);
        SweepOne(Contract.FilledScreen, Write, doc => doc.Errors, Contract.AssertValidScreen, find);
        SweepOne(Contract.FilledLog, Write, doc => doc.Errors, Contract.AssertValidLog, find);
    }

    private static void SweepOne<T>(Func<T> create, Func<T, string> write, Func<T, List<string>> errorsOf, Action<string> assertValid, Func<object, IEnumerable<Break>> find)
        where T : notnull
    {
        var count = find(create()).Count();
        for (var i = 0; i < count; i++)
        {
            var doc = create();
            var broken = find(doc).ElementAt(i);
            broken.Apply();
            var errors = errorsOf(doc);
            if (broken.StopsFile)
            {
                var error = Record.Exception(() => write(doc));
                Assert.True(error is InvalidOperationException, $"{broken.Name}: a broken document was written, or failed with {error}");
                continue;
            }

            string json;
            try
            {
                json = write(doc);
                assertValid(json);
            }
            catch (Exception e)
            {
                throw new Xunit.Sdk.XunitException($"{broken.Name}: {e.Message}");
            }
            Assert.True(errors.Count == (broken.IsError ? 1 : 0), $"{broken.Name}: errors were [{string.Join("; ", errors)}]");
            Assert.DoesNotContain(errors, e => e.Contains("TerraInvicta") || e.Contains("()"));
        }
    }

    // The members that have a value somewhere in the filled documents.
    private static readonly Lazy<HashSet<(Type, string)>> Filled = new(() =>
    {
        var filled = new HashSet<(Type, string)>();
        void Look(object? value)
        {
            if (value is IList list)
            {
                foreach (var item in list) Look(item);
            }
            if (value?.GetType().Namespace != typeof(Ref).Namespace || value is SpendLevel) return;
            foreach (var property in value!.GetType().GetProperties())
            {
                if (property.GetValue(value) is not { } inner) continue;
                filled.Add((value.GetType(), property.Name));
                Look(inner);
            }
        }

        foreach (var doc in new object[] { Contract.FilledSnapshot(), Contract.FilledOdds(), Contract.FilledScreen(), Contract.FilledLog() }) Look(doc);
        return filled;
    });

    // One way to damage a document. IsError: the contract does not allow the result.
    private sealed record Break(string Name, bool IsNumber, bool IsError, bool StopsFile, Action Apply);

    // `ofDocument`: no list lies between the document and this record, so nothing can be dropped.
    private static IEnumerable<Break> Breaks(object record, string path = "", bool ofDocument = true)
    {
        foreach (var property in record.GetType().GetProperties())
        {
            var name = $"{path}/{property.Name}";
            var value = property.GetValue(record);
            var required = property.GetCustomAttribute<JsonPropertyAttribute>()!.Required == Required.Always;
            if (value is double)
            {
                yield return new Break(name, true, true, false, () => property.SetValue(record, double.NaN));
                continue;
            }
            if (value is int or bool or SpendLevel) continue;
            // Another record of the same type has it.
            if (value is null && Filled.Value.Contains((record.GetType(), property.Name))) continue;
            Assert.True(value is string or IList or Dictionary<string, double> || value?.GetType().Namespace == typeof(Ref).Namespace,
                $"{name}: the sweeps do not cover {value?.GetType().Name ?? "a null in the filled document"}");

            yield return new Break(name, false, required, required && ofDocument, () => property.SetValue(record, null));
            switch (value)
            {
                case string:
                    break;
                case Dictionary<string, double> map:
                    foreach (var key in map.Keys.ToList())
                    {
                        yield return new Break($"{name}/{key}", true, true, false, () => map[key] = double.NaN);
                    }
                    break;
                case IList list:
                    for (var i = 0; i < list.Count; i++)
                    {
                        var at = i;
                        yield return new Break($"{name}/{i}", false, true, false, () => list[at] = null);
                        if (list[i] is string) continue;
                        foreach (var inner in Breaks(list[i]!, $"{name}/{i}", false)) yield return inner;
                    }
                    break;
                default:
                    foreach (var inner in Breaks(value!, name, ofDocument && required)) yield return inner;
                    break;
            }
        }
    }

    [Fact]
    public void Every_record_has_a_readable_name()
    {
        var records = typeof(SnapshotDoc).Assembly.GetTypes()
            .Where(t => t.IsPublic && t.GetProperties().Any(p => p.IsDefined(typeof(JsonPropertyAttribute))))
            .Where(t => t != typeof(SnapshotDoc) && t != typeof(OddsDoc) && t != typeof(ScreenDoc) && t != typeof(LogDoc))
            .ToList();
        Assert.Contains(typeof(ControlPoint), records);

        // Even with every name missing.
        Assert.All(records, type => Assert.DoesNotMatch(@"TerraInvicta|\(\)|  | $|^$", Activator.CreateInstance(type)!.ToString()!));
    }

    [Theory]
    [InlineData("<color=#fff>Ann</color>", "Ann")]
    [InlineData("<b><i>Ann</i></b> <size=80%>Lee</size>", "Ann Lee")]
    [InlineData("<COLOR=\"red\">Ann</COLOR>", "Ann")]
    [InlineData("<#ff0000>Ann", "Ann")]
    [InlineData("<sprite name=\"boost\"> Ann", "Ann")]
    [InlineData("Ann<br/>Lee<br>Kim", "Ann Lee Kim")]
    [InlineData("a < b", "a < b")]
    [InlineData("a <b and c> d", "a <b and c> d")]
    [InlineData("1<2>0", "1<2>0")]
    [InlineData("<Unnamed> <big>", "<Unnamed> <big>")]
    [InlineData("", "")]
    [InlineData(null, null)]
    public void Clean_strips_rich_text_tags(string? text, string? expected)
    {
        Assert.Equal(expected, JsonText.Clean(text!));
    }

    [Fact]
    public void Research_that_was_not_ready_fits_the_contract()
    {
        var doc = Contract.FilledSnapshot();
        doc.Nations[0].ResearchMonth = null;
        doc.Nations[0].Unknown.Add("research_month");

        var json = JsonText.Write(doc, doc.Errors);

        Contract.AssertValidSnapshot(json);
        Assert.Contains("\"research_month\":null", json);
        Assert.Empty(doc.Errors);
    }
}
