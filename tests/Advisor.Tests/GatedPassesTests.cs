using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

// With two runners, as the mod has them.
public class GatedPassesTests
{
    private double now;
    private Func<bool> isOpen = () => true;
    private readonly List<string> log = new();
    private readonly PassRunner first;
    private readonly PassRunner second;
    private readonly GatedPasses passes;
    private int stuckReports;

    public GatedPassesTests()
    {
        first = new PassRunner(() => now, 2, 100);
        second = new PassRunner(() => now, 2, 100);
        passes = new GatedPasses(() => isOpen(), () => { Tick(first, "a"); Tick(second, "b"); },
            () => { first.Abandon(Fail); second.Abandon(Fail); }, () => now, 300000, () => stuckReports++);
    }

    private void Fail(Exception e) => log.Add("error");

    private void Tick(PassRunner runner, string name) =>
        runner.Tick(() => { log.Add(name + " identity"); return name; }, () => Pass(name), () => log.Add(name + " done"), Fail);

    private IEnumerator<object> Pass(string name)
    {
        log.Add(name + " start");
        try
        {
            for (var i = 0; i < 4; i++)
            {
                now += 1;
                log.Add(name + " step");
                yield return null!;
            }
        }
        finally
        {
            log.Add(name + " end");
        }
    }

    private List<string> LogOf(Action act)
    {
        log.Clear();
        act();
        return log.ToList();
    }

    [Fact]
    public void Nothing_is_read_while_the_gate_is_closed()
    {
        isOpen = () => false;
        Assert.Empty(LogOf(passes.Tick));
    }

    [Fact]
    public void Closing_discards_both_passes_and_opening_starts_new_ones_at_once()
    {
        passes.Tick();
        isOpen = () => false;
        Assert.Equal(new[] { "a end", "b end" }, LogOf(passes.Tick));
        Assert.Empty(LogOf(passes.Tick));

        isOpen = () => true;
        var opened = LogOf(passes.Tick);
        Assert.Contains("a start", opened);
        Assert.Contains("b start", opened);
    }

    [Fact]
    public void A_gate_that_throws_is_closed_and_silent()
    {
        passes.Tick();
        isOpen = () => throw new InvalidOperationException();
        Assert.Equal(new[] { "a end", "b end" }, LogOf(passes.Tick));
    }

    [Fact]
    public void An_abandoned_pass_does_not_end_the_wait_after_a_finished_one()
    {
        for (var i = 0; i < 3; i++) passes.Tick();
        Assert.Contains("a done", log);
        isOpen = () => false;
        passes.Tick();
        isOpen = () => true;
        Assert.DoesNotContain("a start", LogOf(passes.Tick));
    }

    [Fact]
    public void A_gate_that_stays_closed_is_reported_once_after_the_limit_until_it_opens()
    {
        isOpen = () => false;
        passes.Tick();
        now += 299999;
        passes.Tick();
        Assert.False(passes.IsStuck);
        Assert.Equal(0, stuckReports);

        now += 1;
        passes.Tick();
        passes.Tick();
        Assert.True(passes.IsStuck);
        Assert.Equal(1, stuckReports);

        isOpen = () => true;
        passes.Tick();
        Assert.False(passes.IsStuck);
    }

    [Fact]
    public void Any_opening_starts_the_limit_again()
    {
        for (var i = 0; i < 10; i++)
        {
            isOpen = () => false;
            passes.Tick();
            now += 200000;
            passes.Tick();
            Assert.False(passes.IsStuck);
            isOpen = () => true;
            passes.Tick();
        }
        Assert.Equal(0, stuckReports);
    }

    [Fact]
    public void A_gate_that_keeps_throwing_also_counts_as_stuck()
    {
        isOpen = () => throw new InvalidOperationException();
        passes.Tick();
        now += 300000;
        passes.Tick();
        Assert.True(passes.IsStuck);
    }
}
