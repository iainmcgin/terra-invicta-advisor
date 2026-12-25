namespace TerraInvictaAdvisor.Tests;

// Shows as skipped elsewhere, so a run on Linux does not look like proof.
[AttributeUsage(AttributeTargets.Method)]
public sealed class WindowsFactAttribute : FactAttribute
{
    public WindowsFactAttribute()
    {
        if (!OperatingSystem.IsWindows()) Skip = "Needs Windows file locking.";
    }
}
