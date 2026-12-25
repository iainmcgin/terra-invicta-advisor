using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class ReadsTests
{
    [Fact]
    public void An_optional_section_that_throws_is_dropped_whole()
    {
        var errors = new List<string>();
        List<int>? found = [];
        IEnumerator<object> Section()
        {
            found.Add(1);
            yield return new object();
            throw new InvalidOperationException("a secret");
        }

        IEnumerator<object> section = Section();
        Assert.True(Reads.Moves(section, "orgs", () => found = null, errors, Log));
        Assert.False(Reads.Moves(section, "orgs", () => found = null, errors, Log));

        Assert.Null(found);
        Assert.Equal(["orgs left out: InvalidOperationException"], errors);
        Assert.Equal(["orgs left out: a secret"], logged);
    }

    [Fact]
    public void An_optional_section_that_ends_keeps_what_it_read()
    {
        var errors = new List<string>();
        bool dropped = false;
        Assert.False(Reads.Moves(new List<object>().GetEnumerator(), "orgs", () => dropped = true, errors, Log));
        Assert.False(dropped);
        Assert.Empty(errors);
    }

    private readonly List<string> logged = new();

    // Main gives the exception to FailureLog, which writes its place and leaves out the message.
    private void Log(string what, Exception e) => logged.Add(what + ": " + e.Message);

    private const string Secret = "secret base on Ceres";

    private readonly List<string> errors = new();
    private readonly Fleet fleet = new() { Id = 8, Name = "First Fleet" };
    private readonly RecordReads reads;

    public ReadsTests() => reads = new RecordReads(fleet, errors);

    private static T Throw<T>() => throw new InvalidOperationException(Secret);

    [Fact]
    public void Condition_that_throws_does_not_hold()
    {
        Assert.True(Reads.Holds(() => true));
        Assert.False(Reads.Holds(() => false));
        Assert.False(Reads.Holds(Throw<bool>));
    }

    [Fact]
    public void Failed_public_condition_is_reported_once()
    {
        Assert.True(Reads.HoldsOrReports("a nation", () => true, errors));
        Assert.False(Reads.HoldsOrReports("a nation", () => false, errors));
        Assert.Empty(errors);

        Assert.False(Reads.HoldsOrReports("a nation", Throw<bool>, errors));
        Assert.False(Reads.HoldsOrReports("a nation", Throw<bool>, errors));
        Assert.Equal(["a nation could not be read (InvalidOperationException)"], errors);
    }

    [Fact]
    public void Value_that_is_none_differs_from_one_that_failed()
    {
        Assert.Null(reads.Optional("delta_v_kps", () => (double?)null));
        Assert.Empty(fleet.Unknown);
        Assert.Empty(errors);

        Assert.Null(reads.Optional("delta_v_kps", Throw<double?>));
        Assert.Equal(["delta_v_kps"], fleet.Unknown);
        Assert.Single(errors);
    }

    [Fact]
    public void Visible_field_keeps_its_value()
    {
        Assert.Equal("Mars", reads.Gated("destination", () => true, () => "Mars"));
        Assert.Empty(fleet.Unknown);
        Assert.Empty(errors);
    }

    [Fact]
    public void Visible_field_with_no_value_is_not_unknown()
    {
        Assert.Null(reads.Gated<string>("destination", () => true, () => null!));
        Assert.Empty(fleet.Unknown);
        Assert.Empty(errors);
    }

    [Fact]
    public void Hidden_field_is_never_read()
    {
        var read = false;
        Assert.Null(reads.Gated("destination", () => false, () => { read = true; return "Mars"; }));
        Assert.False(read, "The value was read although the condition was false.");
        Assert.Equal(["destination"], fleet.Unknown);
        Assert.Empty(errors);
    }

    [Fact]
    public void Failed_condition_looks_the_same_as_a_hidden_field()
    {
        var read = false;
        Assert.Null(reads.Gated("destination", Throw<bool>, () => { read = true; return "Mars"; }));
        Assert.False(read, "The value was read although the condition failed.");
        Assert.Equal(["destination"], fleet.Unknown);
        Assert.Empty(errors);
        Assert.False(reads.Broken);
    }

    [Fact]
    public void Failed_read_is_unknown_and_reported_without_the_message()
    {
        Assert.Null(reads.Gated("delta_v_kps", () => true, Throw<double?>));
        Assert.Null(reads.Optional("ship_count", Throw<int?>));
        Assert.Equal(["delta_v_kps", "ship_count"], fleet.Unknown);
        Assert.Equal(
            ["fleet 8 (First Fleet): delta_v_kps could not be read (InvalidOperationException)",
             "fleet 8 (First Fleet): ship_count could not be read (InvalidOperationException)"],
            errors);
        Assert.False(reads.Broken, "A record that can say `unknown` was dropped.");
    }

    [Fact]
    public void Value_that_is_not_ready_is_unknown_and_never_read()
    {
        var read = false;
        Assert.Null(reads.GatedWhenReady("delta_v_kps", () => true, () => false, "some fleets were not ready",
            () => { read = true; return (double?)0; }));
        Assert.Null(reads.GatedWhenReady("ship_count", () => true, Throw<bool>, "some fleets were not ready", () => (int?)0));
        Assert.False(read, "The old value was read although it was not ready.");
        Assert.Equal(["delta_v_kps", "ship_count"], fleet.Unknown);
        Assert.Equal(["some fleets were not ready"], errors);
    }

    // For what is often not ready: `unknown` has it, and an error in every answer would only distract.
    [Fact]
    public void Value_that_is_not_ready_can_be_unknown_without_an_error()
    {
        Assert.Null(reads.GatedWhenReady("delta_v_kps", () => true, () => false, null, () => (double?)0));
        Assert.Equal(["delta_v_kps"], fleet.Unknown);
        Assert.Empty(errors);
    }

    [Fact]
    public void Hidden_value_does_not_show_whether_it_is_ready()
    {
        var asked = false;
        foreach (Func<bool> visible in new[] { () => false, Throw<bool> })
        {
            Assert.Null(reads.GatedWhenReady("delta_v_kps", visible, () => { asked = true; return false; },
                "some fleets were not ready", () => (double?)1));
        }
        Assert.False(asked, "The game was asked about a value that the player may not see.");
        Assert.Equal(["delta_v_kps"], fleet.Unknown);
        Assert.Empty(errors);
    }

    [Fact]
    public void Ready_value_is_read_and_can_be_zero()
    {
        Assert.Equal(0, reads.GatedWhenReady("delta_v_kps", () => true, () => true, "some fleets were not ready", () => (double?)0));
        Assert.Empty(fleet.Unknown);
        Assert.Empty(errors);
    }

    [Fact]
    public void Type_that_would_turn_a_failure_into_zero_is_refused()
    {
        Assert.Throws<ArgumentException>(() => reads.Optional("ship_count", () => 1));
        Assert.Throws<ArgumentException>(() => reads.Gated("ship_count", () => true, () => 1));
        Assert.Throws<ArgumentException>(() => reads.Gated("ship_count", () => false, () => 1));
    }

    [Fact]
    public void Failed_required_read_drops_the_record_with_one_report()
    {
        Assert.Equal(5, reads.Required("id", () => 5));
        Assert.False(reads.Broken);

        reads.Required("ship_count", Throw<int>);
        reads.Required("delta_v_kps", Throw<double>);
        Assert.True(reads.Broken);
        Assert.Equal(["fleet 8 (First Fleet) left out: ship_count could not be read (InvalidOperationException)"], errors);
        Assert.Empty(fleet.Unknown);
    }

    [Fact]
    public void Record_that_cannot_say_unknown_is_dropped()
    {
        var tech = new Tech { DataName = "TechA", Name = "Tech A" };
        var techReads = new RecordReads(tech, errors);
        Assert.Null(techReads.Optional("leader", Throw<Ref>));
        Assert.True(techReads.Broken, "A null leader would claim that nobody leads.");
        Assert.Equal(["tech TechA (Tech A) left out: leader could not be read (InvalidOperationException)"], errors);
    }

    [Fact]
    public void Field_is_listed_as_unknown_once()
    {
        reads.Hide("name");
        reads.Hide("name");
        Assert.Equal(["name"], fleet.Unknown);
    }

    [Fact]
    public void Failed_list_is_reported_in_general_words()
    {
        Assert.Equal([1, 2], Reads.List("the list", () => new[] { 1, 2 }, errors));
        Assert.Empty(errors);

        Assert.Empty(Reads.List("the list of known fleets", Throw<string[]>, errors));
        Assert.Empty(Reads.List<string>("the list of known habs", () => null!, errors));
        Assert.Equal(["the list of known fleets could not be read (InvalidOperationException)", "the list of known habs could not be read"], errors);
    }

    [Fact]
    public void Quiet_read_reports_nothing()
    {
        Assert.Equal("a", Reads.OrNull(() => "a"));
        Assert.Null(Reads.OrNull(Throw<string>));
    }

    [Fact]
    public void A_failure_reported_once_does_not_show_how_many_things_it_concerns()
    {
        var errors = new List<string> { "other" };

        Reads.ReportOnce("some councilor attributes were not ready", errors);
        Reads.ReportOnce("some councilor attributes were not ready", errors);

        Assert.Equal(["other", "some councilor attributes were not ready"], errors);
    }

    private static bool Holds(string answer) => answer == "throws" ? throw new InvalidOperationException() : answer == "yes";

    [Theory]
    [InlineData(new[] { "no", "yes" }, true)]
    [InlineData(new[] { "throws", "yes" }, true)]
    [InlineData(new[] { "no", "no" }, false)]
    [InlineData(new string[0], false)]
    public void Whether_one_holds_is_known_if_the_failed_ones_cannot_change_it(string[] answers, bool expected) =>
        Assert.Equal(expected, Reads.AnyHolds(answers, Holds));

    // As false, it would take an org out of a list that then looks complete.
    [Fact]
    public void Whether_one_holds_is_not_known_when_none_does_and_one_failed() =>
        Assert.Null(Reads.AnyHolds(["no", "throws"], Holds));
}
