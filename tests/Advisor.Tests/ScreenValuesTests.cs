using System.Globalization;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class ScreenValuesTests
{
    [Theory]
    [InlineData(0f, 3.79f, 0, 3.7)]
    [InlineData(2.9f, 7.99f, 2, 7)]
    [InlineData(5.25f, 5.25f, 5.3, 5.3)]
    [InlineData(0f, 0f, 0, 0)]
    [InlineData(999.9f, 1500.1f, 999, 2000)]
    public void Site_output_before_a_survey_has_only_the_digits_on_screen(float lowest, float highest, double low, double high)
    {
        Assert.Equal([low, high], ScreenValues.SiteOutput(lowest, highest));
    }

    [Theory]
    [InlineData(-1, 0)]
    [InlineData(0, 0)]
    [InlineData(9.99, 0)]
    [InlineData(10, 1)]
    [InlineData(19.99, 1)]
    [InlineData(20, 2)]
    [InlineData(30, 3)]
    [InlineData(40, 4)]
    [InlineData(49.99, 4)]
    [InlineData(50, 5)]
    [InlineData(500, 5)]
    public void Each_fifth_of_the_war_value_lights_one_light(float hate, int lights) =>
        Assert.Equal(lights, ScreenValues.ThreatLights(hate, 50, warGoal: false));

    [Theory]
    [InlineData(null, null)]
    [InlineData("", "")]
    [InlineData("  It worked.\r\n\r\n\tRoll\u00a012\n", "It worked. Roll 12")]
    public void Laid_out_text_becomes_one_line(string? text, string? expected) => Assert.Equal(expected, ScreenValues.OneLine(text!));

    [Fact]
    public void War_goal_lights_all_whatever_the_hate() => Assert.Equal(5, ScreenValues.ThreatLights(0, 50, warGoal: true));

    [Fact]
    public void Ratio_that_is_not_a_number_lights_none() => Assert.Equal(0, ScreenValues.ThreatLights(0, 0, warGoal: false));

    [Theory]
    [InlineData("", "10", 10)]
    [InlineData("", "9.99+", 9.99)]
    [InlineData("", "0.125", 0.125)]
    [InlineData("de-DE", "10", 10)]
    [InlineData("de-DE", "9,9", 9.9)]
    [InlineData("de-DE", "9.9+", 9.9)]
    [InlineData("de-DE", "9.99+", 9.99)]
    [InlineData("de-DE", "1,25", 1.25)]
    public void Sustainability_is_the_number_in_the_text(string culture, string shown, double expected)
    {
        var before = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = CultureInfo.GetCultureInfo(culture);
            Assert.Equal(expected, ScreenValues.Sustainability(shown));
        }
        finally
        {
            CultureInfo.CurrentCulture = before;
        }
    }

    // A separator that is ignored would turn 9.9 into 99.
    [Theory]
    [InlineData("", "9,9")]
    [InlineData("de-DE", "9.9")]
    public void Sustainability_with_the_wrong_separator_throws(string culture, string shown)
    {
        var before = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = CultureInfo.GetCultureInfo(culture);
            Assert.Throws<FormatException>(() => ScreenValues.Sustainability(shown));
        }
        finally
        {
            CultureInfo.CurrentCulture = before;
        }
    }

    [Theory]
    [InlineData("")]
    [InlineData("-")]
    [InlineData("n/a")]
    public void Sustainability_without_a_number_throws(string shown) =>
        Assert.Throws<FormatException>(() => ScreenValues.Sustainability(shown));

    [Theory]
    [InlineData(0f, 0)]
    [InlineData(0.04f, 0)]
    [InlineData(12.39f, 12.3)]
    [InlineData(-12.39f, -12.3)]
    [InlineData(999.96f, 999.9)]
    [InlineData(1234f, 1200)]
    [InlineData(1250f, 1300)]
    [InlineData(12345f, 12300)]
    [InlineData(-12345f, -12300)]
    [InlineData(1234567f, 1200000)]
    [InlineData(2.56e9f, 2.6e9)]
    public void Stock_has_no_more_digits_than_the_screen(float amount, double expected)
    {
        Assert.Equal(expected, ScreenValues.Stock(amount, small: false));
        if (Math.Abs(amount) >= 1000) Assert.Equal(expected, ScreenValues.Stock(amount, small: true));
    }

    [Theory]
    [InlineData(0f, 0)]
    [InlineData(12.34f, 12.3)]
    [InlineData(0.1234f, 0.12)]
    [InlineData(0.01234f, 0.012)]
    [InlineData(0.001234f, 0.0012)]
    [InlineData(0.0001234f, 0.000123)] // 123 micro
    [InlineData(0.0000001234f, 0.000000123)] // 123 nano
    public void Small_stock_keeps_the_digits_that_the_screen_shows(float amount, double expected) =>
        Assert.Equal(expected, ScreenValues.Stock(amount, small: true), 12);

    [Theory]
    [InlineData(0.314f, 0.31)]
    [InlineData(0.316f, 0.32)]
    [InlineData(0.125f, 0.13)]
    [InlineData(1f, 1)]
    public void Opinion_has_no_more_digits_than_the_screen(float fraction, double expected) =>
        Assert.Equal(expected, ScreenValues.WholePercent(fraction));

    [Fact]
    public void A_cut_chance_is_the_hundredth_the_screen_shows()
    {
        // As a double, 0.29f is 0.28999999165534973.
        for (var percent = 0; percent <= 100; percent++)
        {
            Assert.Equal(percent / 100.0, ScreenValues.Hundredths(percent / 100f));
        }
        Assert.True(double.IsNaN(ScreenValues.Hundredths(float.NaN)));
        Assert.True(double.IsInfinity(ScreenValues.Hundredths(float.PositiveInfinity)));
    }

    // The core of an outpost or platform has -2.
    [Theory]
    [InlineData(10, 8, -2, true)]
    [InlineData(10, 9, -2, false)]
    [InlineData(10, 12, -2, false)]
    [InlineData(9.6f, 8, -2, true)] // The game rounds the capacity to a whole number first.
    [InlineData(9.4f, 8, -2, false)]
    [InlineData(10, 12, 0, true)] // Above capacity, the game counts what is free as 0.
    public void Hab_needs_free_mission_control(float capacity, float use, int change, bool enough) =>
        Assert.Equal(enough, ScreenValues.HasMissionControlFor(capacity, use, change));

    // The lines of TINationState.CanLeaveFederationFeedback, whose first one is the sum of the rest.
    [Theory]
    [InlineData("Requirements: <c>FAIL</c>\r\n-A must not lead: <c>PASS</c>\r\n-Held for 90 days (12 remaining): <c>FAIL</c>\r\n-<h>B may veto</h>\r\n", ": <c>FAIL</c>", "Held for 90 days (12 remaining)")]
    [InlineData("Wymagania: NIE\n\u2013 A nie: NIE\n\u2013 B nie: NIE\n", ": NIE", "A nie|B nie")]
    [InlineData("Requirements: PASS\n-A must not lead: PASS\n", ": FAIL", "")]
    [InlineData("", ": FAIL", "")]
    public void Only_the_conditions_that_fail_are_named(string feedback, string failed, string expected)
    {
        Assert.Equal(expected, string.Join("|", ScreenValues.FailedConditions(feedback, failed)));
    }

    [Theory]
    [InlineData("0", 0)]
    [InlineData("214", 214)]
    [InlineData("-3", -3)]
    public void A_whole_amount_is_the_number_that_the_window_shows(string shown, double amount) =>
        Assert.Equal(amount, ScreenValues.WholeAmount(shown));

    // Read as something else it would be a wrong limit.
    [Theory]
    [InlineData("")]
    [InlineData("1.2K")]
    [InlineData("1,200")]
    [InlineData("12.5")]
    [InlineData("New Text")]
    public void A_whole_amount_is_not_guessed(string shown) =>
        Assert.Throws<FormatException>(() => ScreenValues.WholeAmount(shown));
}
