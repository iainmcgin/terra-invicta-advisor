using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace TerraInvictaAdvisor.Core
{
    // Every line that the game has told the player in one session. The game drops its messages after a
    // while, and their reports after a few days, so they are kept here.
    //
    // A pass is Begin, Add for each line that the game has now, newest first, and all steps of Finish. It can be
    // dropped after any step: the next one finds what is missing. No step's work grows with the number of new lines.
    public sealed class LogMemory
    {
        public const int Limit = 1000;

        // The game tells each shot of a bombardment. Without a limit of their own they would push out the rest.
        public const int ShotLimit = 100;
        private const string ShotTemplates = "Rapid_";

        // The whole file is written each time.
        public const double WriteIntervalMs = 5000;

        private sealed class Line
        {
            public DateTime When;
            public string Key;
            public Kept Among;
            public LogEntry Entry; // Unchanged once it is in Kept: the writer's thread reads it too.
        }

        // Newest first.
        private sealed class Kept
        {
            public readonly List<Line> Lines = new List<Line>();
            public readonly int Limit;
            public DateTime ForgottenUpTo = DateTime.MinValue;

            public Kept(int limit)
            {
                Limit = limit;
            }
        }

        private readonly Kept shots = new Kept(ShotLimit);
        private readonly Kept others = new Kept(Limit - ShotLimit);
        private readonly Dictionary<string, List<Line>> byKey = new Dictionary<string, List<Line>>();
        private int lastNumber;

        // The next four belong to the pass in progress.
        private readonly Dictionary<string, int> told = new Dictionary<string, int>(); // By source and key.
        private readonly List<Line> found = new List<Line>(); // Oldest first.
        private readonly Dictionary<string, int> foundByKey = new Dictionary<string, int>();
        private DateTime now;

        private List<Payment> payments;
        private List<string> errors = new List<string>();
        private bool catchingUp = true;
        private bool changed = true; // The file can still be that of another session.
        private double notBeforeMs = double.NegativeInfinity;

        public LogMemory(string session)
        {
            Session = session;
        }

        public string Session { get; private set; }

        public void Begin(DateTime date)
        {
            now = date;
            told.Clear();
            found.Clear();
            foundByKey.Clear();
        }

        // `template` and `text` only tell lines apart. The template is not exported, because the game's screens
        // never show it. `make` is called for a new line only, and gives null if the line cannot be read.
        //
        // `report` is called once, with a new line. The game decides from its present alert settings who was
        // alerted, so a later call could give a report that the player never saw. For the same reason it is not
        // called for lines from before the mod followed the session.
        //
        // The same line from two sources is kept once, and two equal ones in one source are both kept:
        // EventLog.Add says why.
        public void Add(string source, DateTime when, string template, string text, Func<LogEntry> make, Func<string> report)
        {
            Kept among = template != null && template.StartsWith(ShotTemplates, StringComparison.Ordinal) ? shots : others;
            if (when > now || when <= among.ForgottenUpTo) return;

            string key = when.Ticks.ToString(CultureInfo.InvariantCulture) + "|" + template + "|" + text;
            int before, added;
            told.TryGetValue(source + "|" + key, out before);
            foundByKey.TryGetValue(key, out added);
            List<Line> known;
            int kept = byKey.TryGetValue(key, out known) ? known.Count : 0;
            if (before >= kept + added)
            {
                LogEntry entry = make();
                if (entry == null) return;
                if (!catchingUp) entry.Report = report();
                // The game's lists are newest first: of the same time, the one that comes later is the older.
                found.Insert(FirstIndex(found, l => l.When >= when), new Line { When = when, Key = key, Among = among, Entry = entry });
                foundByKey[key] = added + 1;
            }
            told[source + "|" + key] = before + 1;
        }

        // `failed`: what this pass could not read. `queuesRead` is false if it could not read the game's lines. The
        // lines that are there now then come in a later pass, and are still from before the mod followed the session.
        // So catching up ends only with a pass that has read them.
        public IEnumerator<object> Finish(List<string> failed, bool queuesRead = true)
        {
            ForgetLaterThanNow(shots);
            ForgetLaterThanNow(others);
            foreach (Line line in found)
            {
                Keep(line);
                yield return null;
            }

            if (!errors.SequenceEqual(failed))
            {
                errors = new List<string>(failed);
                changed = true;
            }
            if (queuesRead) catchingUp = false;
        }

        // The caller's number for the state of the ledger that the payments are from. 0: there are none yet.
        public long PaymentsState { get; private set; }

        // The caller must not change the list afterwards.
        public void SetPayments(List<Payment> newest, long state)
        {
            payments = newest;
            PaymentsState = state;
            changed = true;
        }

        // After a time in which the mod was off. What waited to be written then is lost.
        public void Resume()
        {
            catchingUp = true;
            changed = true;
        }

        public bool IsDue(double nowMs, bool lastWriteFailed)
        {
            return (changed || lastWriteFailed) && nowMs >= notBeforeMs;
        }

        // The writer then owns the document and its lists. It shares the entries, which stay as they are.
        public LogDoc Document(string modVersion, string campaignId, string gameDate, double nowMs)
        {
            changed = false;
            notBeforeMs = nowMs + WriteIntervalMs;
            List<LogEntry> entries = Merged();
            return new LogDoc
            {
                ModVersion = modVersion,
                Session = Session,
                CampaignId = campaignId,
                GameDate = gameDate,
                KeptFrom = entries.Count == 0 ? null : entries[entries.Count - 1].Date,
                Errors = new List<string>(errors),
                Entries = entries,
                Payments = payments == null ? null : new List<Payment>(payments),
            };
        }

        private List<LogEntry> Merged()
        {
            var entries = new List<LogEntry>(shots.Lines.Count + others.Lines.Count);
            int shot = 0;
            foreach (Line line in others.Lines)
            {
                while (shot < shots.Lines.Count && IsNewer(shots.Lines[shot], line)) entries.Add(shots.Lines[shot++].Entry);
                entries.Add(line.Entry);
            }
            while (shot < shots.Lines.Count) entries.Add(shots.Lines[shot++].Entry);
            return entries;
        }

        private static bool IsNewer(Line a, Line b)
        {
            return a.When != b.When ? a.When > b.When : a.Entry.Number > b.Entry.Number;
        }

        private void Keep(Line line)
        {
            line.Entry.Number = ++lastNumber;
            List<Line> same;
            if (!byKey.TryGetValue(line.Key, out same)) byKey.Add(line.Key, same = new List<Line>());
            same.Add(line);
            List<Line> lines = line.Among.Lines;
            lines.Insert(FirstIndex(lines, l => l.When <= line.When), line);
            changed = true;

            if (lines.Count <= line.Among.Limit) return;
            // The game may still have it, so the date says what not to take again.
            Line oldest = lines[lines.Count - 1];
            line.Among.ForgottenUpTo = oldest.When;
            lines.RemoveAt(lines.Count - 1);
            Unlist(oldest);
        }

        private void ForgetLaterThanNow(Kept kept)
        {
            int later = FirstIndex(kept.Lines, l => l.When <= now);
            if (later == 0) return;
            for (int i = 0; i < later; i++) Unlist(kept.Lines[i]);
            kept.Lines.RemoveRange(0, later);
            changed = true;
        }

        private void Unlist(Line line)
        {
            List<Line> same = byKey[line.Key];
            same.Remove(line);
            if (same.Count == 0) byKey.Remove(line.Key);
        }

        // The index of the first line for which `holds` is true. It must be true for every line after that one.
        private static int FirstIndex(List<Line> lines, Predicate<Line> holds)
        {
            int low = 0;
            int high = lines.Count;
            while (low < high)
            {
                int middle = (low + high) / 2;
                if (holds(lines[middle])) high = middle;
                else low = middle + 1;
            }
            return low;
        }
    }
}
