using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class FailureLogTests
{
    private readonly List<string> written = new();
    private readonly FailureLog log;

    public FailureLogTests() => log = new FailureLog(written.Add);

    private static Exception Thrown(string message)
    {
        try
        {
            throw new InvalidOperationException(message);
        }
        catch (Exception e)
        {
            return e;
        }
    }

    [Fact]
    public void Repeated_failure_is_written_once()
    {
        log.Add("a");
        log.Add("b");
        log.Add("a");
        Assert.Equal(["a", "b"], written);
    }

    [Fact]
    public void Exception_is_written_with_its_place_but_not_its_message()
    {
        log.Add("Pass", Thrown("secret base on Ceres"));
        log.Add("Pass", Thrown("secret base on Vesta"));
        var line = Assert.Single(written);
        Assert.StartsWith("Pass: System.InvalidOperationException", line);
        Assert.Contains(nameof(Thrown), line);
        Assert.DoesNotContain("secret", line);
    }

    // What a static constructor throws says nothing itself: the cause is inside.
    [Fact]
    public void Exceptions_inside_are_written_too_without_their_messages()
    {
        log.Add("Start", new TypeInitializationException("PrivateState", new TypeLoadException("secret", Thrown("secret"))));
        var line = Assert.Single(written);
        Assert.Contains("System.TypeInitializationException", line);
        Assert.Contains("System.TypeLoadException", line);
        Assert.Contains("System.InvalidOperationException", line);
        Assert.Contains(nameof(Thrown), line);
        Assert.DoesNotContain("secret", line);
    }
}
