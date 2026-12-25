using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class StepTimesTests
{
    private double now;

    private IEnumerator<object?> Steps(params double[] lengths)
    {
        foreach (double ms in lengths)
        {
            now += ms;
            yield return null;
        }
    }

    private static int Run(IEnumerator<object?> steps)
    {
        int count = 0;
        while (steps.MoveNext()) count++;
        return count;
    }

    [Fact]
    public void The_longest_step_of_each_part_is_told_in_the_order_of_first_use()
    {
        var times = new StepTimes(() => now, 2);
        Assert.Equal(3, Run(times.Watch("orgs", Steps(0.5, 1.26, 1))));
        Run(times.Watch("fleets", Steps(0.2)));
        Run(times.Watch("orgs", Steps(0.7)));
        Assert.Equal("orgs 1.3, fleets 0.2", times.TakeLongest());
    }

    // The mod waits between two steps, and that time is the game's.
    [Fact]
    public void The_time_between_two_steps_does_not_count()
    {
        var times = new StepTimes(() => now, 2);
        IEnumerator<object?> watched = times.Watch("orgs", Steps(1, 1));
        watched.MoveNext();
        now += 500;
        watched.MoveNext();
        Assert.Equal("orgs 1.0", times.TakeLongest());
    }

    [Fact]
    public void After_a_line_the_times_start_again()
    {
        var times = new StepTimes(() => now, 2);
        times.Note("frame", 9);
        times.TakeLongest();
        times.Note("frame", 2);
        Assert.Equal("frame 2.0", times.TakeLongest());
        Assert.Equal("", times.TakeLongest());
    }

    // The odds sweep does nothing in most frames.
    [Fact]
    public void A_part_that_did_nothing_does_not_hide_its_longest_time()
    {
        var times = new StepTimes(() => now, 2);
        times.Note("odds", 0);
        Assert.Equal("odds 0.0", times.TakeLongest());
        times.Note("odds", 0);
        times.Note("odds", 3.4);
        times.Note("odds", 0);
        Assert.Equal("odds 3.4", times.TakeLongest());
    }

    [Fact]
    public void Steps_over_the_budget_are_told_at_once_and_the_later_ones_together()
    {
        var times = new StepTimes(() => now, 2, 1000);
        Run(times.Watch("orgs", Steps(1.9, 2)));
        Assert.Null(times.TakeOverBudget());
        Run(times.Watch("orgs", Steps(1, 5.04)));
        Assert.Equal("orgs 5.0", times.TakeOverBudget());

        Run(times.Watch("habs", Steps(3, 7)));
        Run(times.Watch("orgs", Steps(4)));
        Assert.Null(times.TakeOverBudget());
        now += 1000;
        Assert.Equal("habs 7.0, orgs 4.0", times.TakeOverBudget());
        now += 5000;
        Assert.Null(times.TakeOverBudget());
    }

    // The two lines are apart, and a whole frame is not a step.
    [Fact]
    public void Steps_over_the_budget_do_not_depend_on_the_line_of_a_trade_window()
    {
        var times = new StepTimes(() => now, 2);
        times.Note("frame", 9);
        Assert.Null(times.TakeOverBudget());
        Run(times.Watch("orgs", Steps(5)));
        Assert.Equal("frame 9.0, orgs 5.0", times.TakeLongest());
        Assert.Equal("orgs 5.0", times.TakeOverBudget());
    }

    // Reads.Moves catches it outside, and drops the part.
    [Fact]
    public void A_failure_passes_through()
    {
        var times = new StepTimes(() => now, 2);
        IEnumerator<object?> watched = times.Watch("orgs", Failing());
        Assert.True(watched.MoveNext());
        Assert.Throws<InvalidOperationException>(() => watched.MoveNext());
    }

    private static IEnumerator<object?> Failing()
    {
        yield return null;
        throw new InvalidOperationException();
    }
}
