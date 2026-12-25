using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class OddsPlanTests
{
    private static List<OddsStep> Order(int[] councilors, int[] targets) =>
        OddsPlan.Order(councilors, targets).ToList();

    [Fact]
    public void All_zero_steps_before_any_max_then_half_then_quarter()
    {
        var levels = Order(new[] { 0, 0, 1 }, new[] { 2, 1, 4 }).Select(s => s.Level).ToList();

        var expected = new[] { SpendLevel.Zero, SpendLevel.Max, SpendLevel.Half, SpendLevel.Quarter }
            .SelectMany(level => Enumerable.Repeat(level, 7));
        Assert.Equal(expected, levels);
    }

    [Fact]
    public void Alternates_councilors_within_level()
    {
        var councilors = new[] { 0, 1 };
        var steps = Order(councilors, new[] { 2, 100 });

        Assert.Equal(new[] { 0, 1, 0, 1 }, steps.Take(4).Select(s => councilors[s.Pair]));
        // The councilor with nothing left is skipped.
        Assert.All(steps.Skip(4).Take(98), s => Assert.Equal(1, s.Pair));
        Assert.Equal(SpendLevel.Max, steps[102].Level);
    }

    [Fact]
    public void Works_through_each_councilors_pairs_and_targets_in_order()
    {
        // Councilor ids are arbitrary, their pairs are interleaved, and one pair has no targets.
        var steps = Order(new[] { 7, 3, 7, 3, 7 }, new[] { 2, 1, 0, 2, 1 })
            .Where(s => s.Level == SpendLevel.Zero)
            .Select(s => (s.Pair, s.Target));

        Assert.Equal(new[] { (0, 0), (1, 0), (0, 1), (3, 0), (4, 0), (3, 1) }, steps);
    }

    [Fact]
    public void Every_step_appears_once()
    {
        var councilors = new[] { 0, 1, 2, 0, 1, 0 };
        var targets = new[] { 3, 0, 5, 1, 2, 4 };

        var steps = Order(councilors, targets).Select(s => (s.Pair, s.Target, s.Level)).ToList();

        var expected =
            from pair in Enumerable.Range(0, targets.Length)
            from target in Enumerable.Range(0, targets[pair])
            from level in Enum.GetValues<SpendLevel>()
            select (pair, target, level);
        Assert.Equal(expected.Order(), steps.Order());
    }

    [Theory]
    [InlineData(new int[0], new int[0])]
    [InlineData(new[] { 0, 1 }, new[] { 0, 0 })]
    public void Nothing_to_do_yields_nothing(int[] councilors, int[] targets)
    {
        Assert.Empty(Order(councilors, targets));
    }

    [Fact]
    public void Steps_are_produced_on_demand()
    {
        // Building the whole order first would run out of memory.
        var first = OddsPlan.Order(new[] { 0, 1 }, new[] { int.MaxValue, int.MaxValue }).Take(3);

        Assert.Equal(new[] { (0, 0), (1, 0), (0, 1) }, first.Select(s => (s.Pair, s.Target)));
    }

    [Fact]
    public void Mismatched_lengths_are_rejected_at_the_call()
    {
        Assert.Throws<ArgumentException>(() => { OddsPlan.Order(new[] { 0, 1 }, new[] { 1 }); });
    }
}
