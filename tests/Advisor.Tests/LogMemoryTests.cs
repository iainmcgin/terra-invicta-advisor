using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class LogMemoryTests
{
    private static readonly DateTime Noon = new(2027, 3, 1, 12, 0, 0);
    private static readonly DateTime Later = Noon.AddYears(1);

    private readonly LogMemory memory = new("s");

    // Most tests are about a session that the mod already follows.
    public LogMemoryTests() => Pass(Noon.AddYears(-1));

    private sealed record Told(string Source, DateTime When, string Text, string? Report = null, string Template = "LogCoup");

    private static Told Log(DateTime when, string text, string? report = null) => new("log", when, text, report);

    // One pass over what the game has at that time.
    private void Pass(DateTime now, params Told[] told)
    {
        memory.Begin(now);
        foreach (var line in told) Tell(line);
        End();
    }

    private void End(params string[] failed)
    {
        var rest = memory.Finish([.. failed]);
        while (rest.MoveNext()) { }
    }

    private void Tell(Told line) => memory.Add(line.Source, line.When, line.Template, line.Text,
        () => new LogEntry { Date = line.When.ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture), Kind = "coup", Text = line.Text }, () => line.Report!);

    private LogDoc Written() => memory.Document("0.1.0", null, "2027-03-15", 0);

    private string[] Texts() => Written().Entries.Select(e => e.Text).ToArray();

    [Fact]
    public void Newest_entries_come_first_and_the_oldest_date_is_named()
    {
        Pass(Later, Log(Noon, "noon"), Log(Noon.AddDays(-1), "yesterday"), new Told("news", Noon.AddHours(1), "afternoon"));

        Assert.Equal(["afternoon", "noon", "yesterday"], Texts());
        Assert.Equal("2027-02-28", Written().KeptFrom);
        Contract.AssertValidLog(JsonText.Write(Written(), []));
    }

    [Fact]
    public void Lines_of_the_same_time_keep_the_order_of_the_game()
    {
        Pass(Later, Log(Noon, "c"), Log(Noon, "b"), Log(Noon, "a"));
        Pass(Later, Log(Noon, "d"), Log(Noon, "c"), Log(Noon, "b"), Log(Noon, "a"));
        Assert.Equal(["d", "c", "b", "a"], Texts());
    }

    [Fact]
    public void Numbers_stay_with_their_entry_and_rise_with_each_find()
    {
        Pass(Later, Log(Noon, "b"), Log(Noon.AddDays(-1), "a"));
        Pass(Later, Log(Noon.AddDays(1), "c"), Log(Noon, "b"), Log(Noon.AddDays(-9), "found late"));

        Assert.Equal([("c", 4), ("b", 2), ("a", 1), ("found late", 3)], Written().Entries.Select(e => (e.Text, e.Number)));
    }

    [Fact]
    public void Line_and_report_stay_after_the_game_has_dropped_them()
    {
        Pass(Later, Log(Noon, "a coup", "what happened"));
        Pass(Later, Log(Noon, "a coup"));
        Pass(Later);
        Assert.Equal("what happened", Assert.Single(Written().Entries).Report);
    }

    // The game decides by the alert settings of now who was alerted. A report that comes later is one that the
    // player turned on later, and never saw.
    [Fact]
    public void Report_is_asked_for_only_with_a_new_line()
    {
        Pass(Later, Log(Noon, "a coup"));
        Written();
        Pass(Later, Log(Noon, "a coup", "what happened"));
        Assert.Null(Assert.Single(Written().Entries).Report);
        Assert.False(memory.IsDue(1e9, false));
    }

    // Those lines are from a time when the mod did not see the settings.
    [Fact]
    public void Lines_from_before_the_mod_followed_the_session_have_no_report()
    {
        var fresh = new LogMemory("s");
        foreach (var (text, expected) in new[] { ("old", null), ("new", "report") })
        {
            fresh.Begin(Later);
            fresh.Add("log", Noon, "LogCoup", text, () => new LogEntry { Date = "2027-03-01", Kind = "coup", Text = text }, () => "report");
            var rest = fresh.Finish([]);
            while (rest.MoveNext()) { }
            Assert.Equal(expected, fresh.Document("0.1.0", null, "2027-03-15", 0).Entries.Single(e => e.Text == text).Report);
        }
    }

    // A line that never reads fails in every pass, and must not cost all others their report.
    [Theory]
    [InlineData(false, null)]
    [InlineData(true, "what happened")]
    public void Old_lines_have_no_report_even_if_the_first_pass_could_not_read_the_queues(bool queuesRead, string? report)
    {
        memory.Resume();
        memory.Begin(Later);
        var rest = memory.Finish(["something could not be read"], queuesRead);
        while (rest.MoveNext()) { }

        Pass(Later, Log(Noon, "a coup", "what happened"));
        Assert.Equal(report, Assert.Single(Written().Entries).Report);
    }

    [Fact]
    public void Lines_from_while_the_mod_was_off_have_no_report()
    {
        memory.Resume();
        memory.Begin(Later); // A pass that is dropped does not count.
        Pass(Later, Log(Noon, "while off", "what happened"));
        Pass(Later, Log(Noon, "after", "what happened"), Log(Noon, "while off", "what happened"));
        Assert.Equal([("after", "what happened"), ("while off", null)], Written().Entries.Select(e => (e.Text, (string?)e.Report)));
    }

    // Two equal modules can be destroyed at the same time, and a line can be in the news and in a log.
    [Theory]
    [InlineData(2, 0, 2)]
    [InlineData(2, 1, 2)]
    [InlineData(1, 2, 2)]
    [InlineData(1, 1, 1)]
    public void Line_that_was_told_twice_is_kept_twice_in_every_pass(int logged, int news, int kept)
    {
        var told = Enumerable.Repeat(Log(Noon, "destroyed", "how"), logged)
            .Concat(Enumerable.Repeat(new Told("news", Noon, "destroyed", "how"), news)).ToArray();
        Pass(Later, told);
        Pass(Later, told);
        Assert.Equal(kept, Texts().Length);
        Assert.All(Written().Entries, e => Assert.Equal("how", e.Report));
    }

    [Fact]
    public void Messages_of_two_templates_with_the_same_text_are_two()
    {
        Pass(Later, Log(Noon, "same"), Log(Noon, "same") with { Template = "LogOther" });
        Assert.Equal(2, Texts().Length);
    }

    [Fact]
    public void Entries_later_than_the_present_go_and_do_not_come_back()
    {
        Pass(Later, Log(Noon.AddDays(1), "future"), Log(Noon, "a coup"));
        Written();
        Pass(Noon, Log(Noon.AddDays(1), "future"), Log(Noon, "a coup"));
        Assert.True(memory.IsDue(1e9, false));
        Assert.Equal(["a coup"], Texts());
        Pass(Noon, Log(Noon.AddDays(1), "future"));
        Assert.False(memory.IsDue(1e9, false));
    }

    [Fact]
    public void Only_the_oldest_are_forgotten_and_the_game_does_not_bring_them_back()
    {
        var told = Enumerable.Range(0, 950).Reverse().Select(i => Log(Noon.AddHours(i), "hour " + i)).ToArray();
        Pass(Later, told);
        Assert.Equal(LogMemory.Limit - LogMemory.ShotLimit, Texts().Length);
        Assert.Equal(("hour 949", "hour 50"), (Texts()[0], Texts()[^1]));

        Pass(Later, told);
        Assert.False(memory.IsDue(1e9, false), "an entry came back");
    }

    // The game tells each shot of a bombardment.
    [Fact]
    public void Many_shots_do_not_push_out_the_rest()
    {
        var shots = Enumerable.Range(1, 2000).Reverse().Select(i => Log(Noon.AddMinutes(i), "shot " + i) with { Template = "Rapid_LogBombardmentShot" });
        Pass(Later, [.. shots, Log(Noon, "a coup")]);
        Assert.Equal(LogMemory.ShotLimit + 1, Texts().Length);
        Assert.Equal(("shot 2000", "a coup"), (Texts()[0], Texts()[^1]));
    }

    [Fact]
    public void Only_the_shots_above_the_limit_go_even_of_one_moment()
    {
        var shots = Enumerable.Range(1, LogMemory.ShotLimit + 50).Reverse()
            .Select(i => Log(Noon, "shot " + i) with { Template = "Rapid_LogBombardmentShot" }).ToArray();
        Pass(Later, shots);
        Assert.Equal((LogMemory.ShotLimit, "shot 150", "shot 51"), (Texts().Length, Texts()[0], Texts()[^1]));

        Pass(Later, shots);
        Assert.False(memory.IsDue(1e9, false), "a shot came back");
    }

    // The steps are what the mod can spread over frames.
    [Fact]
    public void Each_step_takes_in_one_line_and_a_pass_can_stop_between_them()
    {
        var told = Enumerable.Range(0, 1200).Reverse().Select(i => Log(Noon.AddHours(i), "hour " + i)).ToArray();
        memory.Begin(Noon.AddYears(2));
        foreach (var line in told) Tell(line);
        var rest = memory.Finish([]);
        for (var i = 1; i <= 100; i++)
        {
            Assert.True(rest.MoveNext());
            Assert.Equal(i, Texts().Length);
        }

        Pass(Noon.AddYears(2), told);
        Assert.Equal(LogMemory.Limit - LogMemory.ShotLimit, Texts().Length);
        Assert.Equal(("hour 1199", "hour 300"), (Texts()[0], Texts()[^1]));
        var numbers = Written().Entries.Select(e => e.Number).ToArray();
        Assert.Equal(numbers.OrderByDescending(n => n).Distinct(), numbers);
    }

    [Fact]
    public void Pass_that_is_dropped_changes_nothing()
    {
        memory.Begin(Later);
        Tell(Log(Noon, "a coup"));
        Pass(Later, Log(Noon, "a coup"));
        Assert.Equal(1, Assert.Single(Written().Entries).Number);
    }

    [Fact]
    public void Line_that_cannot_be_read_is_left_out_and_tried_again()
    {
        memory.Begin(Later);
        memory.Add("log", Noon, "LogCoup", "a coup", () => null!, () => "report");
        End("a message could not be read");
        Assert.Empty(Written().Entries);
        Assert.Equal(["a message could not be read"], Written().Errors);

        Pass(Later, Log(Noon, "a coup"));
        Assert.Single(Written().Entries);
        Assert.Empty(Written().Errors);
    }

    [Fact]
    public void Only_a_change_is_written()
    {
        Assert.True(memory.IsDue(0, false), "without a first file, that of another session would stay");
        memory.Document("0.1.0", null, "2027-03-15", 0);
        Pass(Later);
        Assert.False(memory.IsDue(1e9, false));

        Pass(Later, Log(Noon, "a coup"));
        Assert.True(memory.IsDue(1e9, false));
        Written();
        Pass(Later, Log(Noon, "a coup"));
        Assert.False(memory.IsDue(1e9, false));

        End("the log could not be read");
        Assert.True(memory.IsDue(1e9, false), "a new error has to be written");
    }

    [Fact]
    public void New_payments_are_written_and_kept()
    {
        Assert.Null(Written().Payments);
        memory.SetPayments([new Payment { Date = "2027-03-01", Reason = "trade", Resource = "Influence", Amount = -5 }], 7);
        Assert.Equal(7, memory.PaymentsState);
        Assert.True(memory.IsDue(1e9, false));
        Assert.NotSame(Written().Payments, Written().Payments); // The writer's thread owns its list.
        Assert.Equal(-5, Assert.Single(Written().Payments).Amount);
        Contract.AssertValidLog(JsonText.Write(Written(), []));
    }

    [Fact]
    public void Writes_keep_their_distance_and_one_that_failed_is_repeated()
    {
        memory.Document("0.1.0", null, "2027-03-15", 1000);
        Pass(Later, Log(Noon, "a coup"));
        Assert.False(memory.IsDue(1000 + LogMemory.WriteIntervalMs - 1, false));
        Assert.True(memory.IsDue(1000 + LogMemory.WriteIntervalMs, false));

        memory.Document("0.1.0", null, "2027-03-15", 10000);
        Assert.False(memory.IsDue(1e9, false));
        Assert.True(memory.IsDue(1e9, lastWriteFailed: true));

        memory.Resume();
        Assert.True(memory.IsDue(1e9, false));
    }

    [Theory]
    [InlineData("LogMissionOutcome", "mission")]
    [InlineData("LogMissionOutcome_Permanent", "mission")]
    [InlineData("AlertNarrativeEvent", "choice")]
    [InlineData("LogNarrativeEventResolution", "choice_result")]
    [InlineData("LogCoup", "coup")]
    [InlineData("LogEnemyCouncilorDetected", "other")]
    [InlineData("", "other")]
    [InlineData(null, "other")]
    public void Every_message_has_a_kind_that_is_not_its_template(string? template, string kind) => Assert.Equal(kind, EventLog.LogKindOf(template!));

    // An army's operation has an outcome too, for every faction, and no screen says more than its text.
    [Theory]
    [InlineData("mission", "CriticalSuccess", "CriticalSuccess")]
    [InlineData("mission", "None", null)]
    [InlineData("other", "CriticalSuccess", null)]
    [InlineData("hab_lost", "Failure", null)]
    public void Only_the_result_of_a_mission_has_an_outcome(string kind, string outcome, string? written) =>
        Assert.Equal(written, EventLog.LogOutcome(kind, outcome));

    // events[] of the snapshot stays as it was, for older servers.
    [Theory]
    [InlineData("AlertNarrativeEvent")]
    [InlineData("LogNarrativeEventResolution")]
    [InlineData("LogMissionOutcome")]
    public void New_kinds_are_not_in_the_snapshot(string template) => Assert.Null(EventLog.KindOf(template));
}
