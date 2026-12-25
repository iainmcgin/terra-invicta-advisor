using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class OddsScheduleTests
{
    private readonly OddsSchedule schedule = new(3000);
    private readonly object campaign = new();
    private double now;

    private object? Due(bool changed = false, bool phase = true) => schedule.Due(campaign, phase, changed, now);

    private object? DueAfter(double ms)
    {
        now += ms;
        return Due();
    }

    [Fact]
    public void Nothing_is_due_outside_the_mission_phase_or_a_campaign()
    {
        for (; now < 10000; now += 1000)
        {
            Assert.Null(Due(phase: false));
            Assert.Null(schedule.Due(null, true, false, now));
        }
    }

    [Fact]
    public void One_sweep_is_due_when_the_phase_has_been_quiet_for_the_settle_time()
    {
        Assert.Null(Due());
        Assert.Null(DueAfter(2999));
        var due = DueAfter(1);
        Assert.NotNull(due);
        // The runner discards a sweep whose identity changes.
        Assert.Same(due, DueAfter(10000));

        schedule.Done();
        Assert.Null(DueAfter(10000));
    }

    [Fact]
    public void A_change_ends_the_sweep_at_once_and_another_is_due_after_the_settle_time()
    {
        Due();
        var first = DueAfter(3000);

        now += 10;
        Assert.Null(Due(changed: true));
        Assert.Null(DueAfter(2999));
        var second = DueAfter(1);
        Assert.NotNull(second);
        Assert.NotSame(first, second);
    }

    // What OddsState.Describe adds: which of the player's incomes are stale.
    [Theory]
    [InlineData(true)]
    [InlineData(false)] // The top bar does not refresh every income on a narrow screen.
    public void An_income_that_goes_stale_leads_to_one_sweep(bool isRefreshed)
    {
        var state = new Fingerprint();
        var due = new HashSet<object>();
        void Run(double ms, int stale)
        {
            for (var end = now + ms; now < end; now += 16)
            {
                state.Begin();
                state.Add(stale);
                if (Due(state.End()) is { } sweep) due.Add(sweep);
            }
        }

        Run(10000, 0);
        Assert.Single(due);
        Run(isRefreshed ? 300 : 10000, 1 << 8);
        Run(60000, isRefreshed ? 0 : 1 << 8);
        Assert.Equal(2, due.Count);
    }

    [Fact]
    public void Each_further_change_starts_the_wait_again()
    {
        Due();
        for (var i = 0; i < 5; i++)
        {
            now += 2000;
            Assert.Null(Due(changed: true));
        }
        Assert.Null(DueAfter(2999));
        Assert.NotNull(DueAfter(1));
    }

    [Fact]
    public void A_change_after_the_sweep_has_finished_makes_another_due()
    {
        Due();
        DueAfter(3000);
        schedule.Done();

        Assert.Null(Due(changed: true));
        Assert.NotNull(DueAfter(3000));
    }

    [Fact]
    public void Another_campaign_makes_another_sweep_due()
    {
        Due();
        Assert.NotNull(DueAfter(3000));

        var other = new object();
        Assert.Null(schedule.Due(other, true, false, now));
        Assert.NotNull(schedule.Due(other, true, false, now + 3000));
    }

    [Fact]
    public void A_phase_that_closes_and_opens_with_nothing_changed_is_swept_again()
    {
        Due();
        Assert.NotNull(DueAfter(3000));
        schedule.Done();
        Assert.Null(Due(phase: false));

        Assert.Null(Due());
        Assert.NotNull(DueAfter(3000));
    }

    // With the runner, as the mod uses them.
    [Fact]
    public void The_runner_sweeps_each_state_once_discards_on_a_change_and_waits_longer_after_a_failure()
    {
        bool changed = false, fails = false;
        int starts = 0, completions = 0, failures = 0;
        var runner = new PassRunner(() => now, 2, 0, 30000);

        IEnumerator<object> Sweep()
        {
            starts++;
            for (var i = 0; i < 4; i++)
            {
                now += 1;
                if (fails) throw new InvalidOperationException();
                yield return null!;
            }
        }

        void Tick()
        {
            runner.Tick(() => Due(changed)!, Sweep, () => { completions++; schedule.Done(); }, _ => failures++);
            changed = false;
        }

        void Wait(double ms)
        {
            now += ms;
            for (var i = 0; i < 10; i++) Tick();
        }

        Tick();
        now += 3000;
        Tick();
        Assert.Equal((1, 0), (starts, completions)); // In progress.
        changed = true;
        Tick();
        Wait(2900);
        Assert.Equal((1, 0), (starts, completions));
        Wait(100);
        Assert.Equal((2, 1), (starts, completions));

        // The next change does not wait for the 30 s.
        changed = true;
        Tick();
        fails = true;
        Wait(3000);
        Assert.Equal((3, 1, 1), (starts, completions, failures));
        fails = false;
        Wait(29000);
        Assert.Equal(3, starts);
        Wait(1000);
        Assert.Equal((4, 2, 1), (starts, completions, failures));
    }

    [Fact]
    public void A_restart_makes_another_sweep_due_with_nothing_else_changed()
    {
        Due();
        DueAfter(3000);
        schedule.Done();
        Assert.Null(DueAfter(10000));

        schedule.Restart();
        Assert.Null(Due());
        Assert.Null(DueAfter(2999));
        Assert.NotNull(DueAfter(1));
    }

    // The gate closes once for each faction, with short openings in between.
    [Fact]
    public void Closing_the_gate_several_times_after_a_sweep_leads_to_one_more_sweep()
    {
        int starts = 0, completions = 0;
        var open = true;
        var runner = new PassRunner(() => now, 2, 0, 30000);

        IEnumerator<object> Sweep()
        {
            starts++;
            yield return null!;
        }

        var passes = new GatedPasses(() => open,
            () => runner.Tick(() => Due()!, Sweep, () => { completions++; schedule.Done(); }, _ => { }),
            () => { runner.Abandon(_ => { }); schedule.Restart(); },
            () => now, 300000, () => { });

        void Run(double ms)
        {
            for (var end = now + ms; now < end; now += 20) passes.Tick();
        }

        Run(10000);
        Assert.Equal((1, 1), (starts, completions));

        for (var i = 0; i < 7; i++)
        {
            open = false;
            Run(500);
            open = true;
            Run(1000);
        }
        Assert.Equal(1, starts);

        Run(60000);
        Assert.Equal((2, 2), (starts, completions));
    }
}
