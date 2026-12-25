using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class CampaignIdentityTests
{
    // Equal to every other one, as two loads of the same save are.
    private sealed class State
    {
        public override bool Equals(object? obj) => obj is State;

        public override int GetHashCode() => 1;
    }

    private readonly CampaignIdentity identity = new();
    private readonly State campaign = new();
    private readonly State faction = new();

    [Fact]
    public void Same_campaign_and_faction_keep_one_object_and_session()
    {
        var first = identity.For(campaign, faction);
        var session = identity.Session;
        Assert.NotNull(first);
        Assert.True(Guid.TryParse(session, out _));

        Assert.Same(first, identity.For(campaign, faction));
        Assert.Equal(session, identity.Session);
    }

    [Theory]
    [InlineData(true, false)]
    [InlineData(false, true)]
    public void New_campaign_or_faction_starts_a_session(bool newCampaign, bool newFaction)
    {
        var first = identity.For(campaign, faction);
        var session = identity.Session;

        var second = identity.For(newCampaign ? new State() : campaign, newFaction ? new State() : faction);
        Assert.NotNull(second);
        Assert.NotEqual(first, second);
        Assert.NotEqual(session, identity.Session);
    }

    [Theory]
    [InlineData(true, false)]
    [InlineData(false, true)]
    public void No_campaign_or_no_faction_is_no_identity(bool noCampaign, bool noFaction)
    {
        identity.For(campaign, faction);
        Assert.Null(identity.For(noCampaign ? null! : campaign, noFaction ? null! : faction));
        Assert.Null(identity.Session);
    }

    private void Frame(bool loaded, int date = 20270315) => identity.Watch(loaded, () => date);

    [Fact]
    public void A_load_that_was_seen_dates_its_session_however_late_that_begins()
    {
        Frame(false);
        Frame(true, 20270305);
        // The gate can stay closed while time runs.
        Frame(true, 20270420);
        identity.For(campaign, faction);
        Assert.Equal("2027-03-05", identity.StartDate);

        Frame(true, 20270501);
        identity.For(campaign, faction);
        Assert.Equal("2027-03-05", identity.StartDate);
    }

    [Fact]
    public void A_campaign_that_was_already_loaded_has_no_start_date()
    {
        Frame(true);
        identity.For(campaign, faction);
        Assert.NotNull(identity.Session);
        Assert.Null(identity.StartDate);
    }

    [Fact]
    public void Turning_the_mod_off_and_on_keeps_the_session_and_its_date()
    {
        Frame(false);
        Frame(true, 20270305);
        identity.For(campaign, faction);
        var session = identity.Session;

        identity.StopWatching();
        Frame(true, 20270420);
        identity.For(campaign, faction);
        Assert.Equal(session, identity.Session);
        Assert.Equal("2027-03-05", identity.StartDate);
    }

    [Theory]
    [InlineData(true)] // At the main menu.
    [InlineData(false)] // In a campaign whose session had not begun.
    public void A_load_while_the_mod_is_off_has_no_start_date(bool fromMenu)
    {
        Frame(false);
        if (!fromMenu) Frame(true, 20270305);
        identity.StopWatching();

        Frame(true, 20270420);
        identity.For(campaign, faction);
        Assert.Null(identity.StartDate);
    }

    [Fact]
    public void Each_load_has_its_own_date()
    {
        Frame(false);
        Frame(true, 20270305);
        identity.For(campaign, faction);
        Frame(false);
        Frame(true, 20270101);
        identity.For(new State(), new State());
        Assert.Equal("2027-01-01", identity.StartDate);
    }

    // The records since the load are of the session before, and they are still true.
    [Fact]
    public void Another_faction_in_the_same_load_begins_a_session_without_a_date()
    {
        Frame(false);
        Frame(true, 20270305);
        identity.For(campaign, faction);
        identity.For(campaign, new State());
        Assert.Null(identity.StartDate);
    }

    [Fact]
    public void A_date_that_cannot_be_read_is_left_out()
    {
        Frame(false);
        Frame(true, 0);
        identity.For(campaign, faction);
        Assert.Null(identity.StartDate);

        Frame(false);
        identity.Watch(true, () => throw new InvalidOperationException());
        Frame(true);
        identity.For(new State(), new State());
        Assert.Null(identity.StartDate);
    }

    [Fact]
    public void It_does_not_keep_an_unloaded_campaign_alive()
    {
        var identity = new CampaignIdentity();
        var (campaign, faction) = Load(identity);

        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();

        Assert.False(campaign.IsAlive);
        Assert.False(faction.IsAlive);
        Assert.NotNull(identity.Session);
    }

    // Not inlined, so that no local keeps the objects alive.
    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    private static (WeakReference, WeakReference) Load(CampaignIdentity identity)
    {
        object campaign = new(), faction = new();
        identity.For(campaign, faction);
        return (new WeakReference(campaign), new WeakReference(faction));
    }
}
