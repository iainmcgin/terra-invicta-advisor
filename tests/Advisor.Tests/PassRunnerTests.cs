using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class PassRunnerTests
{
    private double now;
    private object? who = "campaign-a";
    private int starts;
    private int items;
    private int completions;
    private int disposals;
    private bool clockBroken;
    private readonly List<Exception> errors = new();

    private PassRunner Runner(double budgetMs = 2, double intervalMs = 100) =>
        new(() => clockBroken ? throw new InvalidOperationException("clock") : now, budgetMs, intervalMs);

    // A pass of `count` items that each take `cost` ms on the fake clock.
    private IEnumerator<object> Pass(int count, double cost)
    {
        try
        {
            for (var i = 0; i < count; i++)
            {
                now += cost;
                items++;
                yield return i;
            }
        }
        finally
        {
            disposals++;
        }
    }

    private void Tick(PassRunner runner, int count = 10, double cost = 1) =>
        runner.Tick(() => who!, () => { starts++; return Pass(count, cost); }, () => completions++, errors.Add);

    [Fact]
    public void Stops_when_budget_spent_and_resumes_next_tick()
    {
        var runner = Runner();

        Tick(runner, count: 5);
        Assert.Equal(2, items);
        Assert.Equal(2, runner.LastTickMs);

        Tick(runner, count: 5);
        Assert.Equal(4, items);

        Tick(runner, count: 5);
        Assert.Equal(5, items);
        Assert.Equal(1, runner.LastTickMs);
        Assert.Equal(1, starts);
        Assert.Equal(1, completions);
        Assert.Equal(1, disposals);
        Assert.Empty(errors);
    }

    [Fact]
    public void Always_advances_at_least_one_item()
    {
        var runner = Runner(budgetMs: 0.001);

        Tick(runner, cost: 50);
        Assert.Equal(1, items);
        Assert.Equal(50, runner.LastTickMs);

        Tick(runner, cost: 50);
        Assert.Equal(2, items);
    }

    [Theory]
    [InlineData(0)]
    [InlineData(-1.5)]
    public void No_budget_does_nothing(double budget)
    {
        var runner = Runner();
        Tick(runner);
        runner.BudgetMs = budget;
        var asked = false;

        runner.Tick(() => { asked = true; return "other"; }, () => Pass(1, 1), () => completions++, errors.Add);

        Assert.False(asked);
        Assert.Equal(2, items);
        Assert.Equal(0, disposals);
        Assert.Equal(0, runner.LastTickMs);

        runner.BudgetMs = 3;
        Tick(runner);
        Assert.Equal(5, items);
        Assert.Equal(1, starts);
    }

    [Fact]
    public void Budget_starts_at_the_constructor_value()
    {
        Assert.Equal(7, Runner(budgetMs: 7).BudgetMs);
        Assert.Equal(0, Runner().LastTickMs);
    }

    [Fact]
    public void Two_runners_share_one_budget()
    {
        var first = Runner();
        var second = Runner();

        Tick(first, count: 1, cost: 0.5);
        second.BudgetMs = 2 - first.LastTickMs;
        Tick(second, cost: 0.5);
        Assert.Equal(1 + 3, items);

        // The first runner is now waiting, so the second gets everything.
        Tick(first, count: 1, cost: 0.5);
        Assert.Equal(0, first.LastTickMs);
        second.BudgetMs = 2 - first.LastTickMs;
        Tick(second, cost: 0.5);
        Assert.Equal(4 + 4, items);
    }

    [Fact]
    public void Waits_interval_after_completion()
    {
        var runner = Runner();

        Tick(runner, count: 1);
        Assert.Equal(1, completions);

        now += 99;
        Tick(runner, count: 1);
        Assert.Equal(1, starts);
        Assert.Equal(0, runner.LastTickMs);

        now += 1;
        Tick(runner, count: 1);
        Assert.Equal(2, starts);
        Assert.Equal(2, completions);
    }

    [Fact]
    public void Identity_change_discards_pass()
    {
        var runner = Runner();
        Tick(runner);

        who = "campaign-b";
        Tick(runner);

        // The old pass is disposed and a new one starts in the same tick.
        Assert.Equal(1, disposals);
        Assert.Equal(2, starts);
        Assert.Equal(4, items);
        Assert.Equal(0, completions);
        Assert.Empty(errors);
    }

    [Fact]
    public void Lost_identity_discards_pass_and_restarts_without_waiting()
    {
        var runner = Runner();
        Tick(runner);

        who = null;
        Tick(runner);
        Assert.Equal(1, disposals);
        Assert.Equal(2, items);

        who = "campaign-a";
        Tick(runner);
        Assert.Equal(2, starts);
        Assert.Equal(0, completions);
    }

    [Fact]
    public void Equal_identity_keeps_the_pass()
    {
        var runner = Runner();
        who = new string('a', 3);
        Tick(runner);

        who = new string('a', 3);
        Tick(runner);

        Assert.Equal(1, starts);
        Assert.Equal(0, disposals);
    }

    [Fact]
    public void Identity_change_between_passes_does_not_skip_the_interval()
    {
        var runner = Runner();
        Tick(runner, count: 1);

        who = "campaign-b";
        Tick(runner, count: 1);

        Assert.Equal(1, starts);
    }

    [Fact]
    public void Null_identity_never_starts()
    {
        var runner = Runner();
        who = null;

        Tick(runner);
        now += 1000;
        Tick(runner);

        Assert.Equal(0, starts);
        Assert.Equal(0, completions);
        Assert.Equal(0, runner.LastTickMs);
        Assert.Empty(errors);
    }

    private IEnumerator<object> Failing()
    {
        try
        {
            now += 1;
            yield return 0;
            throw new InvalidOperationException("step");
        }
        finally
        {
            disposals++;
        }
    }

    [Fact]
    public void Throwing_step_reports_and_waits_interval()
    {
        var runner = Runner();
        void Run() => runner.Tick(() => who!, () => { starts++; return Failing(); }, () => completions++, errors.Add);

        Run();

        Assert.Equal("step", Assert.Single(errors).Message);
        Assert.Equal(1, disposals);
        Assert.Equal(0, completions);

        now += 99;
        Run();
        Assert.Equal(1, starts);

        now += 1;
        Run();
        Assert.Equal(2, starts);
    }

    [Fact]
    public void Throwing_start_reports_and_waits_interval()
    {
        var runner = Runner();
        void Run() => runner.Tick(() => who!, () => { starts++; throw new InvalidOperationException("start"); }, () => completions++, errors.Add);

        Run();
        now += 99;
        Run();
        Assert.Equal(1, starts);
        Assert.Equal("start", Assert.Single(errors).Message);

        now += 1;
        Run();
        Assert.Equal(2, starts);
    }

    [Fact]
    public void Null_iterator_reports_and_waits_interval()
    {
        var runner = Runner();
        void Run() => runner.Tick(() => who!, () => { starts++; return null!; }, () => completions++, errors.Add);

        Run();
        Run();

        Assert.Single(errors);
        Assert.Equal(1, starts);
        Assert.Equal(0, completions);
    }

    [Fact]
    public void Throwing_identity_discards_pass_and_reports_once_per_interval()
    {
        var runner = Runner();
        Tick(runner);
        void Run() => runner.Tick(() => throw new InvalidOperationException("identity"), () => Pass(1, 1), () => completions++, errors.Add);

        Run();
        Run();
        Assert.Equal("identity", Assert.Single(errors).Message);
        Assert.Equal(1, disposals);

        now += 100;
        Run();
        Assert.Equal(2, errors.Count);

        now += 100;
        Tick(runner);
        Assert.Equal(2, starts);
    }

    [Fact]
    public void Throwing_completion_reports_and_waits_interval()
    {
        var runner = Runner();
        void Run() => runner.Tick(() => who!, () => { starts++; return Pass(1, 1); }, () => throw new InvalidOperationException("complete"), errors.Add);

        Run();
        now += 99;
        Run();
        Assert.Equal("complete", Assert.Single(errors).Message);
        Assert.Equal(1, starts);

        now += 1;
        Run();
        Assert.Equal(2, starts);
    }

    [Fact]
    public void Throwing_dispose_on_discard_reports_and_still_starts_again()
    {
        var runner = Runner();
        runner.Tick(() => who!, () => { starts++; return new Steps(() => { now += 1; return true; }, () => throw new InvalidOperationException("dispose")); }, () => completions++, errors.Add);

        who = "campaign-b";
        Tick(runner);

        Assert.Equal("dispose", Assert.Single(errors).Message);
        Assert.Equal(2, starts);
        Assert.Equal(2, items);
    }

    [Fact]
    public void Throwing_error_callback_is_swallowed()
    {
        var runner = Runner();
        void Run() => runner.Tick(() => who!, () => { starts++; return Failing(); }, () => completions++, _ => throw new Exception("onError"));

        Run();
        now += 100;
        Run();

        Assert.Equal(2, starts);
        Assert.Equal(2, disposals);
    }

    // A hand-written iterator: a compiler-generated one that threw is already finished, so
    // disposing it would show nothing.
    private sealed class Steps(Func<bool> step, Action dispose) : IEnumerator<object>
    {
        public object Current => 0;
        public bool MoveNext() => step();
        public void Reset() { }
        public void Dispose() => dispose();
    }

    [Fact]
    public void Failed_pass_is_disposed_and_its_time_counts()
    {
        var runner = Runner();

        runner.Tick(
            () => who!,
            () => new Steps(() => { now += 5; throw new InvalidOperationException("step"); }, () => { disposals++; now += 3; }),
            () => completions++,
            errors.Add);

        Assert.Equal("step", Assert.Single(errors).Message);
        Assert.Equal(1, disposals);
        Assert.Equal(8, runner.LastTickMs);
    }

    [Fact]
    public void Time_in_start_counts()
    {
        var runner = Runner();

        runner.Tick(() => who!, () => { now += 7; return Pass(10, 1); }, () => completions++, errors.Add);

        Assert.Equal(1, items);
        Assert.Equal(8, runner.LastTickMs);
    }

    [Fact]
    public void Time_in_a_failed_start_counts()
    {
        var runner = Runner();

        runner.Tick(() => who!, () => { now += 7; throw new InvalidOperationException("start"); }, () => completions++, errors.Add);

        Assert.Equal(7, runner.LastTickMs);
    }

    [Fact]
    public void Time_in_completion_counts()
    {
        var runner = Runner();

        runner.Tick(() => who!, () => Pass(1, 1), () => now += 9, errors.Add);

        Assert.Equal(10, runner.LastTickMs);
    }

    [Fact]
    public void Time_to_discard_a_pass_counts_when_the_identity_is_lost()
    {
        var runner = Runner();
        runner.Tick(() => who!, () => new Steps(() => { now += 2; return true; }, () => now += 4), () => completions++, errors.Add);

        who = null;
        Tick(runner);

        Assert.Equal(4, runner.LastTickMs);
        Assert.Equal(0, starts);
    }

    [Fact]
    public void Broken_clock_does_no_work_reports_once_and_keeps_the_pass()
    {
        var runner = Runner();
        Tick(runner);

        clockBroken = true;
        Tick(runner);
        Tick(runner);
        Assert.Equal("clock", Assert.Single(errors).Message);
        Assert.Equal(2, items);
        Assert.Equal(0, runner.LastTickMs);

        clockBroken = false;
        Tick(runner);
        Assert.Equal(4, items);
        Assert.Equal(1, starts);

        clockBroken = true;
        Tick(runner);
        Assert.Equal(2, errors.Count);
    }

    [Fact]
    public void Clock_breaking_during_a_pass_ends_the_tick()
    {
        var runner = Runner();

        // Without a clock the budget cannot be checked, so going on could stall the frame.
        runner.Tick(() => who!, () => new Steps(() => { items++; clockBroken = true; return true; }, () => disposals++), () => completions++, errors.Add);

        Assert.Equal("clock", Assert.Single(errors).Message);
        Assert.Equal(1, items);
        Assert.Equal(0, disposals);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Clock_breaking_as_a_pass_ends_does_not_escape(bool fails)
    {
        var runner = Runner();
        bool End()
        {
            clockBroken = true;
            return fails ? throw new InvalidOperationException("step") : false;
        }

        runner.Tick(() => who!, () => new Steps(End, () => disposals++), () => completions++, errors.Add);

        Assert.Equal(1, disposals);
        Assert.Equal(fails ? 0 : 1, completions);
        Assert.Contains(errors, e => e.Message == "clock");

        // The interval still applies when the clock works again.
        clockBroken = false;
        now += 99;
        Tick(runner);
        Assert.Equal(0, starts);
        now += 1;
        Tick(runner);
        Assert.Equal(1, starts);
    }

    [Fact]
    public void A_pass_that_is_not_ready_keeps_its_place_and_takes_no_step()
    {
        var runner = Runner();
        var ready = true;
        void TickIfReady() => runner.Tick(() => who!, () => { starts++; return Pass(5, 1); }, () => completions++,
            errors.Add, () => ready);

        TickIfReady();
        ready = false;
        TickIfReady();
        TickIfReady();
        Assert.Equal((1, 2), (starts, items));

        ready = true;
        TickIfReady();
        TickIfReady();
        Assert.Equal((1, 5, 1), (starts, items, completions));
        Assert.Empty(errors);
    }

    [Fact]
    public void A_pass_that_is_not_ready_is_still_discarded_when_its_identity_changes()
    {
        var runner = Runner();
        Tick(runner);
        who = null;

        runner.Tick(() => who!, () => Pass(5, 1), () => completions++, errors.Add, () => false);

        Assert.Equal(1, disposals);
    }

    [Fact]
    public void A_readiness_check_that_throws_fails_the_pass()
    {
        var runner = Runner();
        Tick(runner);

        runner.Tick(() => who!, () => Pass(5, 1), () => completions++, errors.Add, () => throw new InvalidOperationException());

        Assert.Equal((1, 2), (disposals, items));
        Assert.Single(errors);
    }

    [Fact]
    public void The_wait_after_a_failure_can_differ_from_the_wait_after_a_completion()
    {
        var runner = new PassRunner(() => now, 100, 0, 1000);
        var fails = false;
        void TickOnce() => runner.Tick(() => who!, () => { starts++; return fails ? throw new InvalidOperationException() : Pass(1, 1); },
            () => completions++, errors.Add);

        TickOnce();
        TickOnce();
        Assert.Equal((2, 2), (starts, completions));

        fails = true;
        TickOnce();
        TickOnce();
        Assert.Equal(3, starts);
        now += 1000;
        TickOnce();
        Assert.Equal(4, starts);
    }
}
