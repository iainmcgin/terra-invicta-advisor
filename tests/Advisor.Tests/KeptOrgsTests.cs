using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class KeptOrgsTests
{
    private static Org Named(string name) => new() { Id = 9, Name = name, Place = "pool" };

    [Fact]
    public void An_org_is_read_once()
    {
        var kept = new KeptOrgs();
        var errors = new List<string>();
        int reads = 0;
        kept.Read(9, _ => { reads++; return Named("A"); }, errors);
        kept.Read(9, _ => { reads++; return Named("B"); }, errors);
        Assert.Equal(1, reads);
        Assert.Equal("A", kept.Of(9)!.Name);
        Assert.Empty(errors);
    }

    [Fact]
    public void An_org_with_a_failed_field_is_kept_for_this_pass_and_read_again_in_the_next()
    {
        var kept = new KeptOrgs();
        var first = new List<string>();
        kept.Read(9, e => { e.Add("tier failed"); return Named("A"); }, first);
        Assert.Equal(["tier failed"], first);
        Assert.Equal("A", kept.Of(9)!.Name);

        var second = new List<string>();
        kept.Read(9, _ => Named("B"), second);
        Assert.Empty(second);
        Assert.Equal("B", kept.Of(9)!.Name);
    }

    [Fact]
    public void An_org_that_cannot_be_read_is_reported_and_not_there()
    {
        var kept = new KeptOrgs();
        var errors = new List<string>();
        kept.Read(9, e => { e.Add("left out"); return null; }, errors);
        Assert.Null(kept.Of(9));
        Assert.Equal(["left out"], errors);
        Assert.Null(kept.Of(10));
    }
}
