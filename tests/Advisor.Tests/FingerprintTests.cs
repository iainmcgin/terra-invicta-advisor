using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class FingerprintTests
{
    private readonly Fingerprint fingerprint = new();

    private bool Changed(params double[] values)
    {
        fingerprint.Begin();
        foreach (var value in values) fingerprint.Add(value);
        return fingerprint.End();
    }

    [Fact]
    public void The_first_reading_counts_as_a_change_and_the_same_one_again_does_not()
    {
        Assert.True(Changed(1, 2));
        Assert.False(Changed(1, 2));
        Assert.False(Changed(1, 2));
    }

    [Fact]
    public void Any_other_value_order_or_length_is_one_change()
    {
        Changed(1, 2);

        Assert.True(Changed(1, 3));
        Assert.False(Changed(1, 3));
        Assert.True(Changed(3, 1));
        Assert.True(Changed(3, 1, 0));
        Assert.True(Changed(3, 1));
        Assert.False(Changed(3, 1));
        Assert.True(Changed());
        Assert.False(Changed());
    }

    [Fact]
    public void A_value_that_is_no_number_does_not_count_as_a_change_forever()
    {
        Changed(double.NaN);
        Assert.False(Changed(double.NaN));
    }

    [Fact]
    public void A_change_seen_by_a_reading_that_failed_half_way_is_reported_by_the_next()
    {
        Changed(1, 2);

        fingerprint.Begin();
        fingerprint.Add(3);

        Assert.True(Changed(3, 2));
        Assert.False(Changed(3, 2));
    }

    [Fact]
    public void An_unchanged_reading_allocates_nothing()
    {
        void Read()
        {
            fingerprint.Begin();
            for (var i = 0; i < 100; i++) fingerprint.Add(i);
            fingerprint.End();
        }

        Read();
        Read();
        var before = GC.GetAllocatedBytesForCurrentThread();
        for (var i = 0; i < 100; i++) Read();
        Assert.Equal(before, GC.GetAllocatedBytesForCurrentThread());
    }
}
