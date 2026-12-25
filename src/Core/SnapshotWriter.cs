using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;

namespace TerraInvictaAdvisor.Core
{
    // Busy: another program has the file open. Failed: anything else. Both leave the old file in
    // place. If there is none, because there never was or because Windows lost it during the swap,
    // new content that was written in full stays in <name>.tmp.
    internal enum WriteResult { Written, Unchanged, Busy, Failed }

    // Serializes and writes documents on its own thread, so the game's main thread never waits.
    public sealed class SnapshotWriter : IDisposable
    {
        private const int StopTimeoutMs = 500;

        private static readonly Encoding Utf8 = new UTF8Encoding(false);

        private readonly string directory;
        private readonly Action<string, string> swap;
        private readonly Thread thread;

        // `gate` guards these three. It is never held during serialization or file access.
        private readonly object gate = new object();
        private readonly Queue<string> waiting = new Queue<string>(); // Each file name at most once.
        private readonly Dictionary<string, Func<string>> newest = new Dictionary<string, Func<string>>(); // Each makes the text.
        private bool stopping;

        private string failedFile; // Used only by the thread that calls WriteNow.
        private volatile string lastError;
        private readonly HashSet<string> failing = new HashSet<string>(); // Files. Guarded by `lastWrites`.
        private readonly Dictionary<string, DateTime> lastWrites = new Dictionary<string, DateTime>(); // UTC. Its own lock.

        public SnapshotWriter(string directory) : this(directory, Swap)
        {
        }

        // Tests replace the swap: Linux does not refuse to replace an open file, as Windows does.
        internal SnapshotWriter(string directory, Action<string, string> swap)
        {
            this.directory = directory;
            this.swap = swap;
            thread = new Thread(Run) { IsBackground = true, Name = "TerraInvictaAdvisor writer" };
            thread.Start();
        }

        // The latest failure, until the same file is written again.
        public string LastError
        {
            get { return lastError; }
        }

        // When the file was last known to be current, including when its content had not changed. Null: never.
        // For each file, because one that is written every second would hide that another is not.
        public DateTime? LastWriteUtc(string fileName)
        {
            lock (lastWrites)
            {
                DateTime last;
                return lastWrites.TryGetValue(fileName, out last) ? last : (DateTime?)null;
            }
        }

        // Whether the last try to write the file failed. A file that is written only when it changes has to
        // be tried again.
        public bool HasFailed(string fileName)
        {
            lock (lastWrites) return failing.Contains(fileName);
        }

        internal bool ThreadIsAlive
        {
            get { return thread.IsAlive; }
        }

        // Hands `doc` and `errors` over: the caller must not touch them again.
        public void Enqueue(string fileName, SnapshotDoc doc, List<string> errors)
        {
            Enqueue(fileName, () => JsonText.Write(doc, errors));
        }

        public void Enqueue(string fileName, OddsDoc doc, List<string> errors)
        {
            Enqueue(fileName, () => JsonText.Write(doc, errors));
        }

        public void Enqueue(string fileName, ScreenDoc doc, List<string> errors)
        {
            Enqueue(fileName, () => JsonText.Write(doc, errors));
        }

        public void Enqueue(string fileName, LogDoc doc, List<string> errors)
        {
            Enqueue(fileName, () => JsonText.Write(doc, errors));
        }

        private void Enqueue(string fileName, Func<string> serialize)
        {
            lock (gate)
            {
                if (stopping) return;
                if (!newest.ContainsKey(fileName)) waiting.Enqueue(fileName);
                newest[fileName] = serialize;
                Monitor.Pulse(gate);
            }
        }

        // Drops what is still waiting. A write in progress finishes on its own if it takes
        // long. Until then, a new writer for the same folder would share its temporary file.
        public void Dispose()
        {
            lock (gate)
            {
                stopping = true;
                Monitor.Pulse(gate);
            }
            thread.Join(StopTimeoutMs);
        }

        private void Run()
        {
            while (WriteNext())
            {
            }
        }

        // A method of its own so that the written document is not kept alive during the next wait.
        private bool WriteNext()
        {
            string fileName;
            Func<string> serialize;
            lock (gate)
            {
                while (!stopping && waiting.Count == 0) Monitor.Wait(gate);
                if (stopping) return false;
                fileName = waiting.Dequeue();
                serialize = newest[fileName];
                newest.Remove(fileName);
            }

            string json = null;
            try
            {
                json = serialize();
                WriteNow(fileName, json);
            }
            catch (Exception e)
            {
                // An exception that leaves a thread can end the game's process. The message of a failed
                // serialize says which field is broken.
                NoteFailure(fileName, json == null ? e.Message : Describe(e));
            }
            return true;
        }

        // Not for use while the thread is writing the same file: both would use one temporary file.
        internal WriteResult WriteNow(string fileName, string json)
        {
            string target = null;
            string temp = null;
            bool tempIsWhole = false;
            try
            {
                target = Path.Combine(directory, fileName);
                byte[] content = Utf8.GetBytes(json);
                WriteResult result = WriteResult.Unchanged;
                if (!TouchIfSame(target, content))
                {
                    Directory.CreateDirectory(directory);
                    temp = target + ".tmp";
                    File.WriteAllBytes(temp, content);
                    tempIsWhole = true;
                    swap(temp, target);
                    result = WriteResult.Written;
                }
                NoteSuccess(fileName);
                return result;
            }
            catch (Exception e)
            {
                if (tempIsWhole && !File.Exists(target))
                {
                    // ReplaceFile can fail with the target already gone, as with
                    // ERROR_UNABLE_TO_MOVE_REPLACEMENT. The temporary file is then the only copy.
                    if (TryMove(temp, target))
                    {
                        NoteSuccess(fileName);
                        return WriteResult.Written;
                    }
                }
                else
                {
                    DeleteQuietly(temp);
                }
                NoteFailure(fileName, Describe(e));
                return IsBusy(e) ? WriteResult.Busy : WriteResult.Failed;
            }
        }

        // The new modification time tells the server that the content is still current.
        private static bool TouchIfSame(string target, byte[] content)
        {
            try
            {
                var info = new FileInfo(target);
                if (!info.Exists || info.Length != content.Length) return false;
                byte[] old = File.ReadAllBytes(target);
                if (old.Length != content.Length) return false;
                for (int i = 0; i < old.Length; i++)
                {
                    if (old[i] != content[i]) return false;
                }
                File.SetLastWriteTimeUtc(target, DateTime.UtcNow);
                return true;
            }
            catch (FileNotFoundException)
            {
                return false; // Deleted since the check.
            }
            catch (DirectoryNotFoundException)
            {
                return false;
            }
        }

        private static void Swap(string temp, string target)
        {
            if (File.Exists(target)) File.Replace(temp, target, null);
            else File.Move(temp, target);
        }

        private static bool TryMove(string from, string to)
        {
            try
            {
                File.Move(from, to);
                return true;
            }
            catch (Exception)
            {
                return false; // The caller reports the failure that came first.
            }
        }

        private static bool IsBusy(Exception e)
        {
            if (!(e is IOException)) return false;
            switch (e.HResult)
            {
                case unchecked((int)0x80070020): // ERROR_SHARING_VIOLATION
                case unchecked((int)0x80070021): // ERROR_LOCK_VIOLATION
                case unchecked((int)0x80070497): // ERROR_UNABLE_TO_REMOVE_REPLACED, from ReplaceFile
                    return true;
                default:
                    return false;
            }
        }

        private static void DeleteQuietly(string path)
        {
            if (path == null) return;
            try
            {
                File.Delete(path);
            }
            catch (Exception)
            {
                // The next write overwrites it.
            }
        }

        private void NoteSuccess(string fileName)
        {
            lock (lastWrites)
            {
                lastWrites[fileName] = DateTime.UtcNow;
                failing.Remove(fileName);
            }
            if (failedFile == fileName) lastError = null;
        }

        // Not the message of a file error: it can hold the full path, and so the Windows user name.
        private static string Describe(Exception e)
        {
            return e.GetType().Name + " 0x" + e.HResult.ToString("X8", CultureInfo.InvariantCulture);
        }

        private void NoteFailure(string fileName, string reason)
        {
            lock (lastWrites) failing.Add(fileName);
            failedFile = fileName;
            lastError = fileName + ": " + reason;
        }
    }
}
