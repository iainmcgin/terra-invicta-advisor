using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace TerraInvictaAdvisor.Core
{
    // The longest step of each part of a pass. A step cannot be interrupted, so one that is longer than the
    // time per frame shows as a stutter. Never the number of steps: some parts take one for each councilor or
    // fleet that exists, also for hidden ones.
    public sealed class StepTimes
    {
        private const double QuietMs = 300000;

        private readonly Func<double> clockMs;
        private readonly double budgetMs;
        private readonly double quietMs;
        private readonly Longest all = new Longest();
        private readonly Longest overBudget = new Longest(); // Steps only.
        private double quietUntilMs = double.NegativeInfinity;

        // At least `quietMs` pass between two lines about steps that take longer than `budgetMs`.
        public StepTimes(Func<double> clockMs, double budgetMs, double quietMs = QuietMs)
        {
            this.clockMs = clockMs;
            this.budgetMs = budgetMs;
            this.quietMs = quietMs;
        }

        public IEnumerator<object> Watch(string name, IEnumerator<object> steps)
        {
            while (true)
            {
                double began = clockMs();
                bool more = steps.MoveNext();
                double ms = clockMs() - began;
                Note(name, ms);
                if (ms > budgetMs) overBudget.Note(name, ms);
                if (!more) yield break;
                yield return null;
            }
        }

        public void Note(string name, double ms)
        {
            all.Note(name, ms);
        }

        // In milliseconds. Starts again from nothing.
        public string TakeLongest()
        {
            return all.Take();
        }

        // The steps over the budget since it last gave some. Null: none, or it is too soon. Call it on each frame.
        public string TakeOverBudget()
        {
            if (overBudget.IsEmpty || clockMs() < quietUntilMs) return null;
            quietUntilMs = clockMs() + quietMs;
            return overBudget.Take();
        }

        private sealed class Longest
        {
            private readonly List<string> names = new List<string>(); // In the order of first use.
            private readonly Dictionary<string, double> longest = new Dictionary<string, double>();

            public bool IsEmpty
            {
                get { return names.Count == 0; }
            }

            public void Note(string name, double ms)
            {
                double before;
                if (!longest.TryGetValue(name, out before)) names.Add(name);
                if (ms >= before) longest[name] = ms;
            }

            public string Take()
            {
                string text = string.Join(", ", names.Select(n => n + " " + longest[n].ToString("0.0", CultureInfo.InvariantCulture)));
                names.Clear();
                longest.Clear();
                return text;
            }
        }
    }
}
