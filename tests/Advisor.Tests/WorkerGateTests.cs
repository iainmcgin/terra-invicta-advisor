using System.Runtime.CompilerServices;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class WorkerGateTests
{
    private sealed class Faction
    {
        public bool Planning;
    }

    private Faction[]? factions;
    private object? worker;
    private readonly WorkerGate<Faction> gate;

    public WorkerGateTests() => gate = new(() => factions!, f => f.Planning);

    [MethodImpl(MethodImplOptions.NoInlining)]
    private void LoadCampaign(int size = 2) => factions = Enumerable.Range(0, size).Select(_ => new Faction()).ToArray();

    // Methods, and not inlined, so that no local keeps a faction alive.
    [MethodImpl(MethodImplOptions.NoInlining)]
    private void Mark(int faction, bool planning) => factions![faction].Planning = planning;

    private static void Collect()
    {
        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();
    }

    [Fact]
    public void It_is_open_without_a_campaign_and_closed_only_while_an_owner_is_marked()
    {
        Assert.True(gate.IsOpen());
        LoadCampaign();
        Assert.True(gate.IsOpen());
        Mark(1, true);
        Assert.False(gate.IsOpen());
        Assert.False(gate.IsOpen());
        Mark(1, false);
        Assert.True(gate.IsOpen());
    }

    [Fact]
    public void A_worker_forgotten_by_a_load_keeps_it_closed_until_its_owner_is_collected()
    {
        LoadCampaign();
        gate.IsOpen();
        Mark(0, true);
        HoldOwner();

        factions = null;
        Assert.False(gate.IsOpen());
        LoadCampaign();
        Collect();
        Assert.False(gate.IsOpen());

        worker = null;
        Collect();
        Assert.True(gate.IsOpen());
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private void HoldOwner() => worker = factions![0];

    // The mark is set after the last look at the campaign, and the campaign is gone at the next.
    [Fact]
    public void A_worker_that_starts_just_before_or_after_the_unload_is_seen()
    {
        LoadCampaign();
        gate.IsOpen();
        var owner = factions![0];
        owner.Planning = true;
        LoadCampaign();
        Assert.False(gate.IsOpen());

        owner.Planning = false;
        Assert.True(gate.IsOpen());
        owner.Planning = true;
        Assert.False(gate.IsOpen());
    }

    [Fact]
    public void A_failed_read_is_closed()
    {
        Assert.False(new WorkerGate<Faction>(() => throw new InvalidOperationException(), _ => false).IsOpen());
        var broken = new WorkerGate<Faction>(() => new[] { new Faction() }, _ => throw new InvalidOperationException());
        Assert.False(broken.IsOpen());
    }

    [Fact]
    public void Resuming_in_the_same_campaign_or_before_any_changes_nothing()
    {
        gate.Resume(() => true);
        Assert.True(gate.IsOpen());
        LoadCampaign();
        gate.IsOpen();
        gate.Resume(() => false);
        Assert.True(gate.IsOpen());
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void It_stays_closed_when_a_campaign_may_have_come_and_gone_unseen(bool inCampaign)
    {
        LoadCampaign();
        gate.IsOpen();
        if (inCampaign) LoadCampaign();
        else factions = null;

        gate.Resume(() => false);
        Assert.False(gate.IsOpen());
        LoadCampaign();
        Assert.False(gate.IsOpen());
    }

    [Fact]
    public void It_stays_closed_when_the_history_cannot_be_read()
    {
        gate.Resume(() => throw new InvalidOperationException());
        Assert.False(gate.IsOpen());
    }
}
