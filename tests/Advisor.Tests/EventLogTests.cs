using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class EventLogTests
{
    private static readonly DateTime Noon = new(2027, 3, 1, 12, 0, 0);

    private readonly EventLog log = new();

    private static ToldEvent Event(string text, string kind = "coup") => new() { Date = "2027-03-01", Kind = kind, Text = text };

    [Fact]
    public void Newest_events_come_first_whatever_list_they_come_from()
    {
        log.Add("log", Noon, Event("noon"));
        log.Add("log", Noon.AddDays(-1), Event("yesterday"));
        log.Add("log", Noon.AddHours(1), Event("afternoon"));
        Assert.Equal(["afternoon", "noon", "yesterday"], log.Newest(3).Select(e => e.Text));
    }

    [Fact]
    public void Events_of_the_same_time_keep_the_order_of_the_game()
    {
        foreach (string text in new[] { "a", "b", "c" }) log.Add("log", Noon, Event(text));
        Assert.Equal(["a", "b", "c"], log.Newest(3).Select(e => e.Text));
    }

    [Fact]
    public void Only_the_oldest_are_cut()
    {
        for (int i = 0; i < 5; i++) log.Add("log", Noon.AddHours(i), Event("hour " + i));
        Assert.Equal(["hour 4", "hour 3"], log.Newest(2).Select(e => e.Text));
    }

    [Fact]
    public void Event_in_two_lists_of_the_game_is_told_once()
    {
        log.Add("log", Noon, Event("a coup"));
        log.Add("news", Noon, Event("a coup"));
        log.Add("news", Noon, Event("another coup"));
        log.Add("news", Noon.AddHours(1), Event("a coup"));
        Assert.Equal(3, log.Newest(9).Count);
    }

    // Two equal modules can be destroyed at the same time.
    [Theory]
    [InlineData(2, 0, 2)]
    [InlineData(2, 1, 2)]
    [InlineData(2, 2, 2)]
    [InlineData(1, 2, 2)]
    public void Event_that_happened_twice_is_told_twice(int logged, int news, int told)
    {
        for (int i = 0; i < logged; i++) log.Add("log", Noon, Event("a module was destroyed"));
        for (int i = 0; i < news; i++) log.Add("news", Noon, Event("a module was destroyed"));
        Assert.Equal(told, log.Newest(9).Count);
    }

    [Fact]
    public void Report_is_left_out_when_it_could_be_that_of_another_event()
    {
        Assert.Equal("a", EventLog.OnlyText(["a"]));
        Assert.Equal("a", EventLog.OnlyText(["a", "a"]));
        Assert.Null(EventLog.OnlyText(["a", "b"]));
        Assert.Null(EventLog.OnlyText([]));
    }

    [Theory]
    [InlineData("LogMyControlPointCrackedDown", "crackdown")]
    [InlineData("LogMyControlPointPurged", "control_point_lost")]
    [InlineData("LogOurHabControlled", "hab_lost")]
    [InlineData("LogOurShipChangedSides", "ship_changed_sides")]
    [InlineData("LogInitiateOrbitalBombardment", "bombardment")]
    [InlineData("LogHumanHabDetected", "rival_hab_detected")]
    [InlineData("LogAbductions", "alien_abductions")]
    [InlineData("LogXenoformMission", "xenoforming")]
    [InlineData("LogXenoformingDetected", "xenoforming")]
    [InlineData("LogAlienFacilityDetected", "alien_activity")]
    [InlineData("LogTerrorize", "alien_activity")]
    [InlineData("LogAlienCouncilorDetected", "alien_activity")]
    public void Message_has_a_kind(string template, string kind) => Assert.Equal(kind, EventLog.KindOf(template));

    // The player's own missions are in the mission log. A sighting of a human councilor is no event.
    [Theory]
    [InlineData("LogMissionOutcome")]
    [InlineData("LogEnemyCouncilorDetected")]
    [InlineData("LogHabFounded")] // Only the founder gets it.
    [InlineData("LogAlienHabDetected")] // A habitat is no site on Earth.
    [InlineData("")]
    [InlineData(null)]
    public void Any_other_message_has_none(string? template) => Assert.Null(EventLog.KindOf(template));
}
