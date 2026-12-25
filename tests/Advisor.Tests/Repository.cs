namespace TerraInvictaAdvisor.Tests;

internal static class Repository
{
    public static readonly string Root = Find();

    // Fails for a DLL older than its sources too: the tests would judge code that is no longer there.
    public static string BuiltMod()
    {
        var dll = Path.Combine(Root, "build", "TerraInvictaAdvisor.dll");
        Assert.True(File.Exists(dll), $"There is no mod DLL at {dll}. Run ./build.sh first.");
        var built = File.GetLastWriteTimeUtc(dll);
        // As in package.sh. Folders too: deleting a source changes only its folder.
        var restored = Path.Combine(Root, "ref", "obj");
        var newer = new[] { "src", "ref" }.Select(f => Path.Combine(Root, f))
            .SelectMany(f => Directory.EnumerateFileSystemEntries(f, "*", SearchOption.AllDirectories).Prepend(f))
            .Where(f => f != restored && !f.StartsWith(restored + Path.DirectorySeparatorChar, StringComparison.Ordinal))
            .Append(Path.Combine(Root, "build.sh")).Append(Path.Combine(Root, "global.json"))
            .FirstOrDefault(f => File.GetLastWriteTimeUtc(f) > built);
        Assert.True(newer == null, $"The mod DLL is older than {newer}. Run ./build.sh first.");
        return dll;
    }

    private static string Find()
    {
        for (var folder = new DirectoryInfo(AppContext.BaseDirectory); folder != null; folder = folder.Parent)
        {
            if (File.Exists(Path.Combine(folder.FullName, "build.sh"))) return folder.FullName;
        }
        throw new DirectoryNotFoundException("No build.sh above the test binaries.");
    }
}
