using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class SpendFormulaTests
{
    // TIMissionResolution_Contested.GetSuccessChance, in its single precision. `lead` is the attack
    // minus the defence without a spend, and each slider step adds 1.
    private static double Game(double lead, int step)
    {
        var difficulty = (float)(lead + step);
        var tail = 0.5f * MathF.Pow(0.775f, MathF.Abs(difficulty));
        return difficulty >= 0 ? 1f - tail : tail;
    }

    private static double?[] Known(double lead, int maximum, params int[] steps)
    {
        var known = new double?[maximum + 1];
        foreach (var step in steps) known[step] = Game(lead, step);
        return known;
    }

    public static TheoryData<double> Leads => new() { -40, -12.3, -7, -3.4, -1, -0.2, 0, 0.6, 5, 17.9, 40, 90 };

    [Theory]
    [MemberData(nameof(Leads))]
    public void Every_step_comes_out_as_the_game_would_work_it_out(double lead)
    {
        var all = SpendFormula.Fill(Known(lead, 7, 0, 1, 3, 7));

        Assert.NotNull(all);
        for (var step = 0; step <= 7; step++) Assert.Equal(Game(lead, step), all[step], 1e-5);
    }

    [Fact]
    public void The_largest_step_is_enough_to_check_the_formula()
    {
        var all = SpendFormula.Fill(Known(-3, 5, 0, 5));
        Assert.NotNull(all);
        Assert.Equal(Game(-3, 4), all[4], 1e-5);
    }

    // Such as after a game update, or for a mission that counts the spend differently.
    [Theory]
    [InlineData(7)]
    [InlineData(3)]
    public void One_chance_that_does_not_follow_the_formula_refuses_all_of_them(int wrong)
    {
        var known = Known(-3, 7, 0, 1, 3, 7);
        known[wrong] += 0.002;
        Assert.Null(SpendFormula.Fill(known));
    }

    [Fact]
    public void Chances_that_the_spend_does_not_change_are_refused()
    {
        Assert.Null(SpendFormula.Fill([0.4, null, null, 0.4]));
    }

    [Theory]
    [InlineData(0.0, 0.0)] // The game answers 0 for a target that is no longer valid.
    [InlineData(0.0, 0.5)]
    [InlineData(double.NaN, 0.5)]
    [InlineData(0.5, double.NaN)]
    [InlineData(1.5, 1.0)]
    [InlineData(-0.5, 0.5)]
    public void Chances_that_say_nothing_about_the_lead_are_refused(double zero, double maximum) =>
        Assert.Null(SpendFormula.Fill([zero, null, null, maximum]));

    [Fact]
    public void Without_the_first_or_the_last_step_there_is_nothing_to_work_with()
    {
        Assert.Null(SpendFormula.Fill(Known(-3, 7, 1, 3, 7)));
        Assert.Null(SpendFormula.Fill(Known(-3, 7, 0, 1, 3)));
        Assert.Null(SpendFormula.Fill(Known(-3, 0, 0)));
        Assert.Null(SpendFormula.Fill([]));
    }

    [Theory]
    [MemberData(nameof(Leads))]
    public void The_step_above_the_largest_follows_the_same_formula(double lead)
    {
        var all = SpendFormula.Fill(Known(lead, 4, 0, 1, 2, 4), 1);
        Assert.NotNull(all);
        Assert.Equal(6, all.Length);
        Assert.Equal(Game(lead, 5), all[5], 1e-5);
    }

    [Fact]
    public void A_certain_success_stays_certain()
    {
        var all = SpendFormula.Fill([1.0, null, 1.0]);
        Assert.NotNull(all);
        Assert.Equal(1.0, all[1]);
    }
}
