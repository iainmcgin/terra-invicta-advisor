using System.Diagnostics;

namespace TerraInvictaAdvisor.Tests;

public sealed class PackageTests : IDisposable
{
    // A copy of package.sh with small stand-ins for the files it reads.
    private readonly DirectoryInfo root = Directory.CreateTempSubdirectory("advisor-package-");

    public PackageTests()
    {
        File.Copy(Path.Combine(Repository.Root, "package.sh"), At("package.sh"));
        Write("build.sh", "");
        Write("ModInfo.json", "{}");
        Write("src/Core/A.cs", "");
        Write("global.json", "{}");
        Write("ref/A.cs", "");
        Write("build/TerraInvictaAdvisor.dll", "dll");
        Age("build.sh", "global.json", "ref/A.cs", "ref", "src/Core/A.cs", "src/Core", "src");
    }

    public void Dispose() => root.Delete(true);

    private string At(string path) => Path.Combine(root.FullName, path);

    private string Package => At("build/package/TerraInvictaAdvisor");

    private void Write(string path, string content)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(At(path))!);
        File.WriteAllText(At(path), content);
    }

    private void Age(params string[] paths)
    {
        foreach (var path in paths) Directory.SetLastWriteTimeUtc(At(path), DateTime.UtcNow.AddHours(-1));
    }

    private (int ExitCode, string Error) Run()
    {
        using var process = Process.Start(new ProcessStartInfo("bash", [At("package.sh")])
        {
            RedirectStandardError = true,
            RedirectStandardOutput = true,
        })!;
        var output = process.StandardOutput.ReadToEndAsync(); // Beside the other, or a full pipe would stop both.
        var error = process.StandardError.ReadToEnd();
        output.Wait();
        process.WaitForExit();
        return (process.ExitCode, error);
    }

    private static string[] Contents(string folder) => Directory
        .EnumerateFileSystemEntries(folder, "*", SearchOption.AllDirectories)
        .Select(f => Path.GetRelativePath(folder, f)).Order(StringComparer.Ordinal).ToArray();

    [Fact]
    public void Package_has_exactly_two_files()
    {
        var dll = Repository.BuiltMod();
        var package = Path.Combine(Repository.Root, "build", "package", "TerraInvictaAdvisor");
        Assert.True(Directory.Exists(package), $"There is no package at {package}. Run ./package.sh first.");
        Assert.Equal(["ModInfo.json", "TerraInvictaAdvisor.dll"], Contents(package));
        Assert.True(File.ReadAllBytes(dll).SequenceEqual(File.ReadAllBytes(Path.Combine(package, "TerraInvictaAdvisor.dll"))),
            "The package holds another build of the DLL. Run ./package.sh first.");
        Assert.True(File.ReadAllBytes(Path.Combine(Repository.Root, "ModInfo.json"))
            .SequenceEqual(File.ReadAllBytes(Path.Combine(package, "ModInfo.json"))),
            "The package holds an old ModInfo.json. Run ./package.sh first.");
    }

    [Fact]
    public void ModInfo_has_the_name_that_the_manager_shows()
    {
        using var info = System.Text.Json.JsonDocument.Parse(File.ReadAllText(Path.Combine(Repository.Root, "ModInfo.json")));
        Assert.True(info.RootElement.TryGetProperty("DisplayName", out var name) && !string.IsNullOrWhiteSpace(name.GetString()),
            "Without a DisplayName the mod's button in Unity Mod Manager is blank, and typing in the filter box throws.");
        foreach (var guide in new[] { "README.md", "docs/live-checks.md" })
        {
            Assert.True(File.ReadAllText(Path.Combine(Repository.Root, guide)).Contains(name.GetString()!, StringComparison.Ordinal),
                $"{guide} does not say what the mod is called in the manager's window.");
        }
    }

    // Each file with its text, and each folder.
    private string[] OutsideBuild() => Contents(root.FullName)
        .Where(f => f != "build" && !f.StartsWith("build" + Path.DirectorySeparatorChar, StringComparison.Ordinal))
        .Select(f => File.Exists(At(f)) ? f + ": " + File.ReadAllText(At(f)) : f).ToArray();

    [Fact]
    public void Leftovers_are_removed_and_nothing_else_changes()
    {
        Write("build/package/TerraInvictaAdvisor/old.json", "{}");
        var before = OutsideBuild();
        Assert.Equal((0, ""), Run());
        Assert.Equal(["ModInfo.json", "TerraInvictaAdvisor.dll"], Contents(Package));
        Assert.Equal(before, OutsideBuild());
    }

    [Fact]
    public void A_missing_dll_fails_and_leaves_no_package()
    {
        Assert.Equal(0, Run().ExitCode);
        File.Delete(At("build/TerraInvictaAdvisor.dll"));
        AssertRefused("run ./build.sh");
    }

    [Fact]
    public void A_missing_ModInfo_fails_and_leaves_no_package()
    {
        Assert.Equal(0, Run().ExitCode);
        File.Delete(At("ModInfo.json"));
        AssertRefused("no ModInfo.json");
    }

    [Theory]
    [InlineData("src/Core/A.cs")]
    [InlineData("ref/A.cs")]
    [InlineData("global.json")]
    [InlineData("build.sh")]
    public void A_dll_older_than_what_it_is_made_from_fails_and_leaves_no_package(string path)
    {
        Assert.Equal(0, Run().ExitCode);
        File.SetLastWriteTimeUtc(At(path), DateTime.UtcNow.AddHours(1));
        AssertRefused("run ./build.sh");
    }

    // NuGet writes there, also when nothing is built.
    [Fact]
    public void What_a_restore_writes_does_not_make_the_dll_out_of_date()
    {
        Write("ref/obj/project.assets.json", "{}");
        Age("ref");
        File.SetLastWriteTimeUtc(At("ref/obj/project.assets.json"), DateTime.UtcNow.AddHours(1));
        Directory.SetLastWriteTimeUtc(At("ref/obj"), DateTime.UtcNow.AddHours(1));
        Assert.Equal((0, ""), Run());
    }

    [Fact]
    public void A_deleted_source_makes_the_dll_out_of_date()
    {
        File.Delete(At("src/Core/A.cs"));
        Directory.SetLastWriteTimeUtc(At("src/Core"), DateTime.UtcNow.AddHours(1));
        AssertRefused("run ./build.sh");
    }

    [Fact]
    public void A_link_out_of_the_build_folder_is_refused()
    {
        Write("game/TerraInvictaAdvisor/save", "");
        Directory.CreateSymbolicLink(At("build/package"), At("game"));
        Assert.Contains("is a link", Run().Error);
        Assert.Equal(["save"], Contents(At("game/TerraInvictaAdvisor")));
    }

    private void AssertRefused(string advice)
    {
        var (exitCode, error) = Run();
        Assert.Equal(1, exitCode);
        Assert.Contains(advice, error);
        Assert.False(Directory.Exists(Package), "A refused run left a package that looks current.");
    }
}
