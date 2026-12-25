using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class OddsResultsTests
{
    private readonly OddsDoc doc = new() { Session = "s", GameDate = "2027-03-15" };
    private readonly List<Exception> noted = new();

    private OddsResults Results(int cap = 1000, Func<double, double>? shown = null) => new(doc, cap, shown ?? (chance => chance), noted.Add);

    private static OddsMission Contested(params double?[] spends) => new()
    {
        Councilor = new Ref { Id = 6, Name = "Ann" }, Mission = "GainInfluence", MissionName = "Control Nation",
        Resource = "Influence", Spends = spends,
    };

    private static OddsMission Certain(double? cost) => new()
    {
        Councilor = new Ref { Id = 6, Name = "Ann" }, Mission = "Advise", MissionName = "Advise",
        Certain = true, Resource = "Influence", Spends = new[] { cost, cost, cost, cost },
    };

    private static void Name(OddsResults results, int pair, int count)
    {
        for (var i = 0; i < count; i++)
        {
            var id = 100 + i;
            results.NameTarget(pair, i, () => new Ref { Id = id, Name = "T" + id });
        }
    }

    private static void EvaluateAll(OddsResults results, Func<OddsStep, double> chance)
    {
        foreach (var step in results.Steps())
        {
            results.Evaluate(step, () => chance(step));
        }
    }

    // Returns the number of steps.
    private static int Finish(OddsResults results) => results.Finish().Count();

    private List<(SpendLevel, int)> Rows() => doc.NotComputed.Select(n => (n.SpendLevel, n.TargetsMissing)).ToList();

    // What the sweep reports must already fit the contract: the writer's repair would drop
    // things without changing `complete`.
    private void AssertNothingLeftToRepair()
    {
        var before = (doc.Entries.Count, doc.NotComputed.Count, doc.Errors.Count, doc.Entries.Sum(e => e.Chances.Count));
        Contract.AssertValidOdds(JsonText.Write(doc, doc.Errors));
        Assert.Equal(before, (doc.Entries.Count, doc.NotComputed.Count, doc.Errors.Count, doc.Entries.Sum(e => e.Chances.Count)));
    }

    [Fact]
    public void A_full_sweep_is_complete_and_its_chances_ascend_by_spend()
    {
        var results = Results();
        Name(results, results.Add(Contested(0, 128, 8, 2), 2), 2);
        EvaluateAll(results, s => 0.1 * (int)s.Level);
        Finish(results);

        Assert.True(doc.Complete);
        Assert.Equal(8, doc.Evaluations);
        Assert.Equal(1000, doc.Cap);
        Assert.Empty(doc.NotComputed);
        Assert.Empty(doc.Errors);
        Assert.Equal(new[] { 100, 101 }, doc.Entries.Select(e => e.Target.Id));
        Assert.All(doc.Entries, e =>
        {
            Assert.False(e.Certain);
            Assert.Equal("Influence", e.Resource);
            Assert.Equal(new[] { (0.0, 0.0), (2, 0.1 * 3), (8, 0.1 * 2), (128, 0.1) }, e.Chances.Select(c => (c.Spend, c.Value)));
        });
        AssertNothingLeftToRepair();
    }

    [Fact]
    public void An_empty_sweep_is_complete()
    {
        Finish(Results());
        Assert.True(doc.Complete);
        AssertNothingLeftToRepair();
    }

    [Fact]
    public void Levels_with_the_same_spend_are_computed_once_and_not_reported()
    {
        var results = Results(cap: 1);
        Name(results, results.Add(Contested(0, 1, 0, 0), 1), 1);
        EvaluateAll(results, _ => 0.5);
        Finish(results);

        Assert.Equal(0, Assert.Single(doc.Entries.Single().Chances).Spend);
        Assert.Equal(new[] { (SpendLevel.Max, 1) }, Rows());
        Assert.False(doc.Complete);
    }

    [Fact]
    public void The_cap_leaves_a_row_for_every_level_that_was_not_reached()
    {
        var results = Results(cap: 3);
        Name(results, results.Add(Contested(0, 4, 2, 1), 2), 2);
        EvaluateAll(results, _ => 0.5);
        Finish(results);

        Assert.Equal(3, doc.Evaluations);
        Assert.False(doc.Complete);
        Assert.Equal(new[] { (SpendLevel.Max, 1), (SpendLevel.Half, 2), (SpendLevel.Quarter, 2) }, Rows());
        AssertNothingLeftToRepair();
    }

    [Fact]
    public void A_mission_that_was_never_reached_has_rows_for_all_its_levels()
    {
        var results = Results(cap: 0);
        Name(results, results.Add(Contested(0, 4, 2, 1), 3), 3);
        EvaluateAll(results, _ => 0.5);
        Finish(results);

        Assert.Empty(doc.Entries);
        Assert.False(doc.Complete);
        Assert.Equal(new[] { (SpendLevel.Zero, 3), (SpendLevel.Max, 3), (SpendLevel.Half, 3), (SpendLevel.Quarter, 3) }, Rows());
        Assert.All(doc.NotComputed, n =>
            Assert.Equal((6, "GainInfluence", "Control Nation"), (n.Councilor.Id, n.Mission, n.MissionName)));
        AssertNothingLeftToRepair();
    }

    [Theory]
    [InlineData(double.NaN)]
    [InlineData(double.PositiveInfinity)]
    [InlineData(double.NegativeInfinity)]
    public void A_chance_that_is_not_finite_is_not_computed(double bad)
    {
        var results = Results();
        Name(results, results.Add(Contested(0, 4, 2, 1), 2), 2);
        EvaluateAll(results, s => s.Level == SpendLevel.Max && s.Target == 1 ? bad : 0.5);
        Finish(results);

        Assert.Equal(8, doc.Evaluations);
        Assert.False(doc.Complete);
        Assert.Equal(new[] { (SpendLevel.Max, 1) }, Rows());
        Assert.Equal(new[] { 0.0, 1, 2 }, doc.Entries[1].Chances.Select(c => c.Spend));
        AssertNothingLeftToRepair();
    }

    [Fact]
    public void A_call_that_throws_counts_as_an_evaluation_and_is_not_computed()
    {
        var results = Results();
        Name(results, results.Add(Contested(0, 0, 0, 0), 1), 1);
        EvaluateAll(results, _ => throw new InvalidOperationException("the raw chance is 0.123456"));
        Finish(results);

        Assert.Equal(1, doc.Evaluations);
        Assert.False(doc.Complete);
        Assert.Equal(new[] { (SpendLevel.Zero, 1) }, Rows());
        Assert.Empty(doc.Entries);
        Assert.Empty(doc.Errors);
        Assert.Single(noted);
    }

    [Fact]
    public void A_skipped_step_is_reported_but_is_not_an_evaluation()
    {
        var results = Results();
        Name(results, results.Add(Contested(0, 0, 0, 0), 2), 2);
        results.Evaluate(results.Steps().First(), () => 0.5);
        Finish(results);

        Assert.Equal(1, doc.Evaluations);
        Assert.Equal(new[] { (SpendLevel.Zero, 1) }, Rows());
        Assert.False(doc.Complete);
    }

    [Theory]
    [InlineData(null)]
    [InlineData(double.NaN)]
    [InlineData(double.PositiveInfinity)]
    public void A_level_whose_spend_is_unknown_is_never_evaluated_and_has_a_row(double? spend)
    {
        var results = Results();
        Name(results, results.Add(Contested(0, spend, spend, 1), 2), 2);
        EvaluateAll(results, _ => 0.5);
        Finish(results);

        Assert.Equal(4, doc.Evaluations);
        Assert.False(doc.Complete);
        Assert.Equal(new[] { (SpendLevel.Max, 2), (SpendLevel.Half, 2) }, Rows());
        AssertNothingLeftToRepair();
    }

    public static TheoryData<Func<Ref?>> BadNames => new()
    {
        () => throw new InvalidOperationException(),
        () => null,
        () => new Ref { Id = 101, Name = null! },
    };

    [Theory]
    [MemberData(nameof(BadNames))]
    public void A_contested_target_without_a_name_is_missing_at_every_level(Func<Ref?> read)
    {
        var results = Results();
        var pair = results.Add(Contested(0, 2, 1, 0), 2);
        Name(results, pair, 1);
        results.NameTarget(pair, 1, read!);
        EvaluateAll(results, _ => 0.5);
        Finish(results);

        Assert.Equal(3, doc.Evaluations);
        Assert.False(doc.Complete);
        Assert.Equal(new[] { (SpendLevel.Zero, 1), (SpendLevel.Max, 1), (SpendLevel.Half, 1) }, Rows());
        AssertNothingLeftToRepair();
    }

    [Theory]
    [InlineData(10.0)]
    [InlineData(0.0)]
    public void A_certain_mission_has_one_chance_and_no_evaluation(double cost)
    {
        var results = Results();
        Name(results, results.Add(Certain(cost), 2), 2);
        Assert.Empty(results.Steps());
        Finish(results);

        Assert.True(doc.Complete);
        Assert.Equal(0, doc.Evaluations);
        Assert.Equal(2, doc.Entries.Count);
        Assert.All(doc.Entries, e =>
        {
            Assert.True(e.Certain);
            var only = Assert.Single(e.Chances);
            Assert.Equal((cost, 1.0), (only.Spend, only.Value));
        });
        AssertNothingLeftToRepair();
    }

    [Theory]
    [InlineData(null)]
    [InlineData(double.NaN)]
    public void A_certain_mission_without_a_cost_is_an_error_not_an_empty_entry(double? cost)
    {
        var results = Results();
        Name(results, results.Add(Certain(cost), 2), 2);
        Finish(results);

        Assert.Empty(doc.Entries);
        Assert.False(doc.Complete);
        Assert.StartsWith("mission Advise (Advise) by councilor 6 (Ann)", Assert.Single(doc.Errors));
        AssertNothingLeftToRepair();
    }

    [Fact]
    public void A_certain_target_without_a_name_is_an_error()
    {
        var results = Results();
        var pair = results.Add(Certain(1), 2);
        Name(results, pair, 1);
        Finish(results);

        Assert.Single(doc.Entries);
        Assert.False(doc.Complete);
        Assert.Single(doc.Errors);
        Assert.Empty(doc.NotComputed);
    }

    [Fact]
    public void An_error_from_elsewhere_makes_the_sweep_incomplete()
    {
        var results = Results();
        doc.Errors.Add("the missions of a councilor could not be read");
        Finish(results);
        Assert.False(doc.Complete);
    }

    [Fact]
    public void A_mission_the_contract_cannot_hold_is_refused()
    {
        var mission = Contested(0, 0, 0, 0);
        mission.MissionName = null;
        Assert.Throws<ArgumentException>(() => Results().Add(mission, 1));
    }

    [Fact]
    public void Steps_keep_the_fair_order_between_councilors()
    {
        var results = Results();
        var other = Contested(0, 1, 1, 1);
        other.Councilor = new Ref { Id = 7, Name = "Bo" };
        Name(results, results.Add(Contested(0, 1, 1, 1), 2), 2);
        Name(results, results.Add(Certain(1), 5), 5);
        Name(results, results.Add(other, 1), 1);

        Assert.Equal(
            new[] { (0, 0, SpendLevel.Zero), (2, 0, SpendLevel.Zero), (0, 1, SpendLevel.Zero), (0, 0, SpendLevel.Max), (2, 0, SpendLevel.Max), (0, 1, SpendLevel.Max) },
            results.Steps().Select(s => (s.Pair, s.Target, s.Level)));
    }

    [Theory]
    [InlineData(0, new[] { 0, 0, 0, 0 })]
    [InlineData(1, new[] { 0, 1, 0, 0 })]
    [InlineData(3, new[] { 0, 3, 1, 0 })]
    [InlineData(7, new[] { 0, 7, 3, 1 })]
    [InlineData(8, new[] { 0, 8, 4, 2 })]
    public void Spend_levels_are_slider_steps_rounded_down(int maximum, int[] expected)
    {
        Assert.Equal(expected, Enum.GetValues<SpendLevel>().Select(level => OddsPlan.SliderStep(level, maximum)));
        Assert.Throws<ArgumentOutOfRangeException>(() => OddsPlan.SliderStep((SpendLevel)9, maximum));
    }

    [Fact]
    public void Finishing_adds_at_most_one_entry_or_row_per_step_and_sets_complete_last()
    {
        var results = Results();
        Name(results, results.Add(Contested(0, 128, 8, 2), 40), 40);
        Name(results, results.Add(Certain(0), 40), 40);
        EvaluateAll(results, _ => 0.5);

        var before = 0;
        foreach (var _ in results.Finish())
        {
            var now = doc.Entries.Count + doc.NotComputed.Count + doc.Errors.Count;
            Assert.InRange(now - before, 0, 1);
            Assert.False(doc.Complete);
            before = now;
        }

        Assert.Equal(80, doc.Entries.Count);
        Assert.True(doc.Complete);
    }

    [Fact]
    public void A_skipped_mission_does_not_make_the_sweep_incomplete()
    {
        doc.SkippedMissions.Add(new SkippedMission
        {
            Councilor = new Ref { Id = 6, Name = "Ann" }, Mission = "ResistWin", MissionName = "Close the Gate",
        });

        Finish(Results());

        Assert.True(doc.Complete);
        AssertNothingLeftToRepair();
    }

    // Slider steps 0 to 7, of which the levels are 0, 7, 3 and 1.
    private static OddsMission EightSteps()
    {
        var mission = Contested(0, 64, 4, 1);
        mission.StepSpends = new double?[] { 0, 1, 2, 4, 8, 16, 32, 64 };
        return mission;
    }

    private static readonly int[] StepOfLevel = [0, 7, 3, 1];

    // An even contest without a spend, and each step adds 1.
    private static double Followed(OddsStep step) => 1 - 0.5 * Math.Pow(0.775f, StepOfLevel[(int)step.Level]);

    private static double Cut(double chance) => Math.Truncate(chance * 100) / 100;

    [Fact]
    public void The_steps_between_the_levels_are_worked_out_and_marked()
    {
        var results = Results(shown: Cut);
        Name(results, results.Add(EightSteps(), 1), 1);
        EvaluateAll(results, Followed);
        Finish(results);

        Assert.Equal(4, doc.Evaluations);
        Assert.True(doc.Complete);
        Assert.Equal(
            new[] { (0.0, 0.5, false), (1, 0.61, false), (2, 0.69, true), (4, 0.76, false), (8, 0.81, true), (16, 0.86, true), (32, 0.89, true), (64, 0.91, false) },
            doc.Entries.Single().Chances.Select(c => (c.Spend, c.Value, c.WorkedOut)));
        AssertNothingLeftToRepair();
    }

    // The digits that the cut removes depend on hidden attributes of the target.
    [Fact]
    public void No_chance_is_written_uncut()
    {
        var results = Results(shown: _ => 0.25);
        Name(results, results.Add(EightSteps(), 2), 2);
        EvaluateAll(results, Followed);
        Finish(results);
        Assert.All(doc.Entries.SelectMany(e => e.Chances), c => Assert.Equal(0.25, c.Value));
        Assert.Equal(16, doc.Entries.Sum(e => e.Chances.Count));
    }

    [Fact]
    public void Chances_that_do_not_follow_the_formula_add_no_steps_and_are_noted_once()
    {
        var results = Results();
        Name(results, results.Add(EightSteps(), 3), 3);
        EvaluateAll(results, s => 0.1 * (int)s.Level + 0.1);
        Finish(results);

        Assert.True(doc.Complete);
        Assert.All(doc.Entries, e => Assert.Equal(4, e.Chances.Count));
        Assert.Single(noted);
    }

    // The levels are computed in the order zero, max, half, quarter.
    [Fact]
    public void A_level_that_the_cap_left_out_is_worked_out_and_not_reported_as_missing()
    {
        var results = Results(cap: 2);
        Name(results, results.Add(EightSteps(), 1), 1);
        EvaluateAll(results, Followed);
        Finish(results);

        Assert.Equal(8, doc.Entries.Single().Chances.Count);
        Assert.Equal(new[] { 0.0, 64 }, doc.Entries.Single().Chances.Where(c => !c.WorkedOut).Select(c => c.Spend));
        Assert.Empty(Rows());
        Assert.True(doc.Complete);
        AssertNothingLeftToRepair();
    }

    [Fact]
    public void Only_targets_whose_level_could_not_be_worked_out_are_counted_as_missing()
    {
        var results = Results(cap: 4);
        Name(results, results.Add(EightSteps(), 2), 2);
        EvaluateAll(results, s => s.Target == 0 ? Followed(s) : 0.1 * (int)s.Level + 0.1);
        Finish(results);

        Assert.Equal(new[] { (SpendLevel.Half, 1), (SpendLevel.Quarter, 1) }, Rows());
        Assert.False(doc.Complete);
    }

    [Fact]
    public void Without_the_largest_spend_nothing_is_worked_out()
    {
        var results = Results(cap: 1);
        Name(results, results.Add(EightSteps(), 1), 1);
        EvaluateAll(results, Followed);
        Finish(results);
        Assert.Single(doc.Entries.Single().Chances);
        Assert.Empty(noted);
    }

    [Fact]
    public void A_step_without_a_known_spend_is_left_out()
    {
        var mission = EightSteps();
        mission.StepSpends![4] = null;
        mission.StepSpends[5] = double.NaN;
        var results = Results();
        Name(results, results.Add(mission, 1), 1);
        EvaluateAll(results, Followed);
        Finish(results);
        Assert.Equal(new[] { 0.0, 1, 2, 4, 32, 64 }, doc.Entries.Single().Chances.Select(c => c.Spend));
    }

    [Fact]
    public void One_step_above_the_stock_is_worked_out_and_marked()
    {
        var mission = EightSteps();
        mission.SpendAboveStock = 128;
        var results = Results(shown: Cut);
        Name(results, results.Add(mission, 1), 1);
        EvaluateAll(results, Followed);
        Finish(results);

        Assert.Equal(4, doc.Evaluations);
        var above = Assert.Single(doc.Entries.Single().Chances, c => c.AboveStock);
        Assert.Same(doc.Entries.Single().Chances[^1], above);
        Assert.Equal((128.0, Cut(1 - 0.5 * Math.Pow(0.775f, 8)), true), (above.Spend, above.Value, above.WorkedOut));
        AssertNothingLeftToRepair();
    }

    // With two steps the game computed both, and there is nothing between them to work out.
    [Fact]
    public void The_step_above_the_stock_needs_no_step_between()
    {
        var mission = Contested(0, 1, 0, 0);
        mission.StepSpends = [0, 1];
        mission.SpendAboveStock = 2;
        var results = Results();
        Name(results, results.Add(mission, 1), 1);
        EvaluateAll(results, s => s.Level == SpendLevel.Max ? 1 - 0.5 * 0.775f : 0.5);
        Finish(results);
        Assert.Equal(new[] { (0.0, false), (1, false), (2, true) }, doc.Entries.Single().Chances.Select(c => (c.Spend, c.AboveStock)));
    }

    [Theory]
    [InlineData(null, true)] // The largest step of the slider, or a cost that could not be read.
    [InlineData(double.NaN, true)]
    [InlineData(128.0, false)] // The game's chances do not follow the formula.
    public void The_step_above_the_stock_is_left_out(double? spend, bool follows)
    {
        var mission = EightSteps();
        mission.SpendAboveStock = spend;
        var results = Results();
        Name(results, results.Add(mission, 1), 1);
        EvaluateAll(results, s => follows ? Followed(s) : 0.1 * (int)s.Level + 0.1);
        Finish(results);
        Assert.DoesNotContain(doc.Entries.Single().Chances, c => c.AboveStock);
        Assert.True(doc.Complete);
    }

    // One chance alone cannot show that the mission follows the formula.
    [Fact]
    public void Without_a_step_that_can_be_paid_there_is_none_above_the_stock()
    {
        var mission = Contested(0, 0, 0, 0);
        mission.StepSpends = [0];
        mission.SpendAboveStock = 1;
        var results = Results();
        Name(results, results.Add(mission, 1), 1);
        EvaluateAll(results, _ => 0.5);
        Finish(results);
        Assert.Single(doc.Entries.Single().Chances);
        Assert.Empty(noted);
    }

    [Fact]
    public void A_mission_with_no_targets_has_no_rows()
    {
        var results = Results();
        results.Add(Contested(0, 128, 8, 2), 0);
        Finish(results);
        Assert.True(doc.Complete);
    }
}
