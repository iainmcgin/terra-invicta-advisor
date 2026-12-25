using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class CampaignIdTests
{
    private static readonly DateTime Started = new(2030, 1, 2, 3, 4, 5, 678);

    [Fact]
    public void One_campaign_always_has_the_same_id()
    {
        // As text, because a history kept by an earlier version has to match.
        Assert.Equal("a669f376aeb97f4c", CampaignId.Of(Started));
        Assert.Equal(CampaignId.Of(Started), CampaignId.Of(DateTime.SpecifyKind(Started, DateTimeKind.Utc)));
    }

    [Fact]
    public void Campaigns_a_millisecond_apart_differ() =>
        Assert.Equal(1000, Enumerable.Range(0, 1000).Select(i => CampaignId.Of(Started.AddMilliseconds(i))).Distinct().Count());

    [Fact]
    public void A_save_without_the_moment_has_no_id() => Assert.Null(CampaignId.Of(default));

    // From the reference values of the algorithm.
    [Theory]
    [InlineData("", "cbf29ce484222325")]
    [InlineData("a", "af63dc4c8601ec8c")]
    [InlineData("foobar", "85944171f73967e8")]
    public void The_hash_is_FNV_1a(string text, string expected) => Assert.Equal(expected, CampaignId.Hash(text));
}
