using System.Diagnostics;
using Newtonsoft.Json.Linq;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public sealed class SnapshotWriterTests : IDisposable
{
    private const string Name = "snapshot.dat";
    private static readonly TimeSpan Patience = TimeSpan.FromSeconds(5);

    private readonly string folder = Path.Combine(Path.GetTempPath(), "advisor-tests-" + Guid.NewGuid().ToString("N"));

    private string Target => Path.Combine(folder, Name);

    public void Dispose()
    {
        if (Directory.Exists(folder)) Directory.Delete(folder, recursive: true);
    }

    private static void WaitFor(Func<bool> condition, string failure) =>
        Assert.True(SpinWait.SpinUntil(condition, Patience), failure);

    private static SnapshotDoc Snapshot(string session = "s")
    {
        var doc = Contract.FilledSnapshot();
        doc.Session = session;
        return doc;
    }

    private static OddsDoc Odds(string session)
    {
        var doc = Contract.FilledOdds();
        doc.Session = session;
        return doc;
    }

    // Notes the thread that serializes it.
    private sealed class WatchedList : List<string>, IEnumerable<string>
    {
        public volatile int Thread;

        IEnumerator<string> IEnumerable<string>.GetEnumerator() => Note();

        System.Collections.IEnumerator System.Collections.IEnumerable.GetEnumerator() => Note();

        private IEnumerator<string> Note()
        {
            Thread = Environment.CurrentManagedThreadId;
            return base.GetEnumerator();
        }
    }

    [Fact]
    public void Write_replaces_whole_file()
    {
        using var writer = new SnapshotWriter(folder);

        Assert.Equal(WriteResult.Written, writer.WriteNow(Name, "{\"text\":\"a much longer document\"}"));
        Assert.Equal(WriteResult.Written, writer.WriteNow(Name, "{\"é\":1}"));

        // Exact bytes: UTF-8 with no byte order mark.
        Assert.Equal("{\"é\":1}"u8.ToArray(), File.ReadAllBytes(Target));
        Assert.Null(writer.LastError);
    }

    [Fact]
    public void Unchanged_content_updates_mtime_only()
    {
        var swaps = 0;
        using var writer = new SnapshotWriter(folder, (temp, target) => { swaps++; File.Move(temp, target, true); });
        writer.WriteNow(Name, "{}");
        File.SetLastWriteTimeUtc(Target, DateTime.UtcNow.AddHours(-1));

        Assert.Equal(WriteResult.Unchanged, writer.WriteNow(Name, "{}"));

        Assert.Equal(1, swaps);
        Assert.InRange(File.GetLastWriteTimeUtc(Target), DateTime.UtcNow.AddMinutes(-1), DateTime.UtcNow.AddMinutes(1));
        Assert.Equal("{}", File.ReadAllText(Target));
    }

    [Fact]
    public void Last_write_counts_unchanged_content_but_not_failures()
    {
        Directory.CreateDirectory(folder);
        File.WriteAllText(Target, "old");
        var broken = true;
        using var writer = new SnapshotWriter(folder, (temp, target) =>
        {
            if (broken) throw new IOException("broken");
            File.Move(temp, target, true);
        });
        writer.WriteNow(Name, "{}");
        Assert.Null(writer.LastWriteUtc(Name));

        broken = false;
        writer.WriteNow(Name, "[]");
        var written = writer.LastWriteUtc(Name);
        Assert.NotNull(written);
        Assert.Equal(DateTimeKind.Utc, written.Value.Kind);

        Assert.True(SpinWait.SpinUntil(() => DateTime.UtcNow > written, Patience));
        Assert.Equal(WriteResult.Unchanged, writer.WriteNow(Name, "[]"));
        Assert.True(writer.LastWriteUtc(Name) > written, "Unchanged content is still current, so it counts as written.");
    }

    [Fact]
    public void One_file_does_not_hide_that_another_is_not_written()
    {
        using var writer = new SnapshotWriter(folder);
        writer.WriteNow("screen.dat", "{}");
        Assert.NotNull(writer.LastWriteUtc("screen.dat"));
        Assert.Null(writer.LastWriteUtc(Name));
    }

    [Fact]
    public void Same_length_but_different_content_is_written()
    {
        using var writer = new SnapshotWriter(folder);
        writer.WriteNow(Name, "[1]");

        Assert.Equal(WriteResult.Written, writer.WriteNow(Name, "[2]"));
        Assert.Equal("[2]", File.ReadAllText(Target));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Unchanged_content_is_written_again_after_someone_deletes_it(bool wholeFolder)
    {
        using var writer = new SnapshotWriter(folder);
        writer.WriteNow(Name, "{}");
        if (wholeFolder) Directory.Delete(folder, recursive: true);
        else File.Delete(Target);

        Assert.Equal(WriteResult.Written, writer.WriteNow(Name, "{}"));
        Assert.Equal("{}", File.ReadAllText(Target));
    }

    // Linux lets a file be replaced while it is open, so this raises the error that Windows
    // gives. Real_lock_returns_Busy_and_keeps_old_content checks that Windows does give it.
    [Theory]
    [InlineData(32)] // ERROR_SHARING_VIOLATION
    [InlineData(33)] // ERROR_LOCK_VIOLATION
    [InlineData(1175)] // ERROR_UNABLE_TO_REMOVE_REPLACED
    public void Locked_target_returns_Busy_and_keeps_old_content(int code)
    {
        var locked = false;
        using var writer = new SnapshotWriter(folder, (temp, target) =>
        {
            if (locked) throw new IOException("in use", unchecked((int)0x80070000) | code);
            File.Move(temp, target, true);
        });
        writer.WriteNow(Name, "old");

        locked = true;
        Assert.False(writer.HasFailed(Name));
        Assert.Equal(WriteResult.Busy, writer.WriteNow(Name, "new"));
        Assert.True(writer.HasFailed(Name));
        Assert.False(writer.HasFailed("log.dat"));
        Assert.Equal("old", File.ReadAllText(Target));
        Assert.Equal(new[] { Target }, Directory.GetFiles(folder));
        Assert.Equal($"snapshot.dat: IOException 0x{unchecked((int)0x80070000) | code:X8}", writer.LastError);

        locked = false;
        Assert.Equal(WriteResult.Written, writer.WriteNow(Name, "new"));
        Assert.Null(writer.LastError);
        Assert.False(writer.HasFailed(Name));
    }

    // ReplaceFile can fail after it has removed the target, for example with
    // ERROR_UNABLE_TO_MOVE_REPLACEMENT.
    [Fact]
    public void Swap_that_loses_the_target_still_leaves_the_new_content()
    {
        using var writer = new SnapshotWriter(folder, (temp, target) =>
        {
            File.Delete(target);
            throw new IOException("lost", unchecked((int)0x80070498));
        });
        Directory.CreateDirectory(folder);
        File.WriteAllText(Target, "old");

        Assert.Equal(WriteResult.Written, writer.WriteNow(Name, "new"));

        Assert.Equal("new", File.ReadAllText(Target));
        Assert.Equal(new[] { Target }, Directory.GetFiles(folder));
        Assert.Null(writer.LastError);
    }

    [Fact]
    public void Temp_file_is_kept_when_the_target_is_lost_and_cannot_be_restored()
    {
        using var writer = new SnapshotWriter(folder, (temp, target) =>
        {
            File.Delete(target);
            Directory.CreateDirectory(target); // Makes the move into place fail as well.
            throw new IOException("lost", unchecked((int)0x80070498));
        });
        Directory.CreateDirectory(folder);
        File.WriteAllText(Target, "old");

        Assert.Equal(WriteResult.Failed, writer.WriteNow(Name, "new"));

        Assert.Equal("new", File.ReadAllText(Target + ".tmp"));
        Assert.Equal("snapshot.dat: IOException 0x80070498", writer.LastError);
    }

    [WindowsFact]
    public void Real_lock_returns_Busy_and_keeps_old_content()
    {
        using var writer = new SnapshotWriter(folder);
        writer.WriteNow(Name, "old");

        using (File.Open(Target, FileMode.Open, FileAccess.Read, FileShare.Read))
        {
            Assert.Equal(WriteResult.Busy, writer.WriteNow(Name, "newer"));
        }

        Assert.Equal("old", File.ReadAllText(Target));
        Assert.Equal(WriteResult.Written, writer.WriteNow(Name, "newer"));
    }

    [Fact]
    public void Other_errors_return_Failed()
    {
        Directory.CreateDirectory(Target);
        using var writer = new SnapshotWriter(folder);

        Assert.Equal(WriteResult.Failed, writer.WriteNow(Name, "{}"));
        Assert.StartsWith("snapshot.dat: ", writer.LastError);
        // With no target, the temporary file is the only copy.
        Assert.Equal(new[] { Target + ".tmp" }, Directory.GetFiles(folder));
    }

    // The folder is inside the user's profile, so its path holds the Windows user name.
    [Fact]
    public void Failure_does_not_give_the_path()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(folder)!);
        File.WriteAllText(folder, "a file where the folder should be");
        try
        {
            using var writer = new SnapshotWriter(folder);
            Assert.Equal(WriteResult.Failed, writer.WriteNow(Name, "{}"));
            Assert.Matches("^snapshot\\.dat: [A-Za-z]+Exception 0x[0-9A-F]{8}$", writer.LastError);
        }
        finally
        {
            File.Delete(folder);
        }
    }

    [Fact]
    public void Success_with_one_file_does_not_hide_the_failure_of_another()
    {
        Directory.CreateDirectory(Target);
        using var writer = new SnapshotWriter(folder);
        writer.WriteNow(Name, "{}");

        writer.WriteNow("odds.dat", "{}");

        Assert.StartsWith("snapshot.dat: ", writer.LastError);
    }

    [Fact]
    public void No_temp_file_left_behind()
    {
        Directory.CreateDirectory(folder);
        File.WriteAllText(Target + ".tmp", "left by a crash, and longer than the document");
        File.SetLastWriteTimeUtc(Target + ".tmp", DateTime.UtcNow.AddHours(-1));
        using var writer = new SnapshotWriter(folder);

        writer.WriteNow(Name, "{}");
        Assert.InRange(File.GetLastWriteTimeUtc(Target), DateTime.UtcNow.AddMinutes(-1), DateTime.UtcNow.AddMinutes(1));
        writer.WriteNow(Name, "[]");

        Assert.Equal(new[] { Target }, Directory.GetFiles(folder));
        Assert.Equal("[]", File.ReadAllText(Target));
    }

    [Fact]
    public void Enqueue_keeps_only_newest()
    {
        using var writing = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var written = new List<string>();
        using var writer = new SnapshotWriter(folder, (temp, target) =>
        {
            writing.Set();
            release.Wait(Patience);
            var value = (string?)JObject.Parse(File.ReadAllText(temp))["session"];
            File.Move(temp, target, true);
            lock (written) written.Add($"{Path.GetFileName(target)} {value}");
        });

        writer.Enqueue(Name, Snapshot("1"), []);
        Assert.True(writing.Wait(Patience), "The first document was never written.");

        // The writer is stuck on the first document. If Enqueue blocked, this would too.
        writer.Enqueue(Name, Snapshot("2"), []);
        writer.Enqueue("odds.dat", Odds("10"), []);
        writer.Enqueue(Name, Snapshot("3"), []);
        release.Set();

        WaitFor(() => { lock (written) return written.Count >= 3; }, "The pending documents were not written.");
        lock (written) Assert.Equal(new[] { "snapshot.dat 1", "snapshot.dat 3", "odds.dat 10" }, written);
    }

    [Fact]
    public void Documents_are_serialized_on_the_writer_thread()
    {
        using var writer = new SnapshotWriter(folder);

        var notes = new WatchedList { "note" };
        var doc = Snapshot();
        doc.Notes = notes;

        writer.Enqueue(Name, doc, []);

        WaitFor(() => File.Exists(Target), "Nothing was written.");
        Assert.NotEqual(0, notes.Thread);
        Assert.NotEqual(Environment.CurrentManagedThreadId, notes.Thread);
    }

    [Fact]
    public void Broken_document_keeps_the_old_file_and_does_not_stop_the_writer()
    {
        using var writer = new SnapshotWriter(folder);
        writer.WriteNow(Name, "old");
        var broken = Contract.FilledSnapshot();
        broken.PlayerFaction.Name = null!;

        writer.Enqueue(Name, broken, broken.Errors);
        WaitFor(() => writer.LastError != null, "The failure was not reported.");
        Assert.Equal("snapshot.dat: The document cannot be written: player_faction.name missing", writer.LastError);
        Assert.Equal("old", File.ReadAllText(Target));

        var good = Contract.FilledSnapshot();
        writer.Enqueue(Name, good, good.Errors);
        WaitFor(() => writer.LastError == null, "The next document was not written.");
        Contract.AssertValidSnapshot(File.ReadAllText(Target));
    }

    [Fact]
    public void Dispose_stops_thread_within_1s()
    {
        var writer = new SnapshotWriter(folder);
        var clock = Stopwatch.StartNew();

        writer.Dispose();

        Assert.False(writer.ThreadIsAlive);
        Assert.True(clock.ElapsedMilliseconds < 1000, $"Took {clock.ElapsedMilliseconds} ms.");
        writer.Dispose();
        writer.Enqueue(Name, Snapshot(), []);
    }

    [Fact]
    public void Dispose_does_not_wait_for_a_stuck_write()
    {
        using var writing = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var writer = new SnapshotWriter(folder, (temp, target) => { writing.Set(); release.Wait(Patience); });
        writer.Enqueue(Name, Snapshot(), []);
        Assert.True(writing.Wait(Patience), "The document was never written.");
        var clock = Stopwatch.StartNew();

        writer.Dispose();

        Assert.True(clock.ElapsedMilliseconds < 1000, $"Took {clock.ElapsedMilliseconds} ms.");
        release.Set();
        WaitFor(() => !writer.ThreadIsAlive, "The thread kept running after its last write.");
    }
}
