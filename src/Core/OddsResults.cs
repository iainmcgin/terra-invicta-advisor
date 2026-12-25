using System;
using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // A mission that the screen lets one of the player's councilors take now.
    public sealed class OddsMission
    {
        public Ref Councilor { get; set; }

        public string Mission { get; set; }

        public string MissionName { get; set; }

        public bool Certain { get; set; }

        public string Resource { get; set; }

        // By SpendLevel. Null: could not be worked out. A mission without a slider has one cost,
        // the same at every level.
        public double?[] Spends { get; set; }

        // By slider step, from 0 to the largest. Null items could not be worked out, and null means that
        // there is no slider.
        public double?[] StepSpends { get; set; }

        // What the next slider step would cost. Null: the stock does not limit the slider, or it could not be read.
        public double? SpendAboveStock { get; set; }
    }

    // Collects one sweep and writes it into the document, so that whatever is missing is reported.
    public sealed class OddsResults
    {
        private sealed class Pair
        {
            public OddsMission Mission;
            public Ref[] Targets; // Null: not named yet, or the name could not be read.
            // By target, then by SpendLevel, before the cut. Only through `shown` may one get into the document:
            // the digits that the cut removes depend on hidden attributes of the target.
            public double?[][] Chances;
        }

        private static readonly SpendLevel[] Levels = { SpendLevel.Zero, SpendLevel.Max, SpendLevel.Half, SpendLevel.Quarter };

        private readonly OddsDoc doc;
        private readonly Func<double, double> shown;
        private readonly Action<Exception> noteFailure;
        private bool notedFormula;
        private readonly List<Pair> pairs = new List<Pair>();

        // `shown` cuts a chance to what the screen shows. `noteFailure` gets the reasons for failures that
        // the document reports only as a count.
        public OddsResults(OddsDoc doc, int cap, Func<double, double> shown, Action<Exception> noteFailure)
        {
            this.doc = doc;
            this.shown = shown;
            this.noteFailure = noteFailure;
            doc.Cap = cap;
        }

        // Returns the pair's index for NameTarget. OddsStep.Pair is the same index.
        public int Add(OddsMission mission, int targetCount)
        {
            // The writer would drop these later, after `complete` is set.
            if (!IsNamed(mission.Councilor) || mission.Mission == null || mission.MissionName == null)
            {
                throw new ArgumentException("The councilor or mission has no name.");
            }

            var pair = new Pair { Mission = mission, Targets = new Ref[targetCount], Chances = new double?[targetCount][] };
            for (int target = 0; target < targetCount; target++) pair.Chances[target] = new double?[Levels.Length];
            pairs.Add(pair);
            return pairs.Count - 1;
        }

        // A target whose name cannot be read is never evaluated, so it counts as missing.
        public void NameTarget(int pair, int target, Func<Ref> read)
        {
            try
            {
                Ref named = read();
                if (IsNamed(named)) pairs[pair].Targets[target] = named;
            }
            catch (Exception e)
            {
                noteFailure(e);
            }
        }

        // The chances to compute, up to the cap. Start after the last Add.
        public IEnumerable<OddsStep> Steps()
        {
            var councilors = new int[pairs.Count];
            var targetCounts = new int[pairs.Count];
            for (int i = 0; i < pairs.Count; i++)
            {
                councilors[i] = pairs[i].Mission.Councilor.Id;
                targetCounts[i] = pairs[i].Mission.Certain ? 0 : pairs[i].Targets.Length;
            }

            foreach (OddsStep step in OddsPlan.Order(councilors, targetCounts))
            {
                if (doc.Evaluations >= doc.Cap) yield break;
                Pair pair = pairs[step.Pair];
                if (pair.Targets[step.Target] != null && SpendAt(pair, step.Level).HasValue && !IsMerged(pair, step.Level))
                {
                    yield return step;
                }
            }
        }

        // `chance` is one call to the game, before the cut. A step that is not evaluated is reported as missing.
        public void Evaluate(OddsStep step, Func<double> chance)
        {
            doc.Evaluations++;
            try
            {
                double value = chance();
                // The writer would drop a bad number too, but without changing `complete`.
                if (IsFinite(value) && IsFinite(shown(value))) pairs[step.Pair].Chances[step.Target][(int)step.Level] = value;
            }
            catch (Exception e)
            {
                noteFailure(e);
            }
        }

        // Writes the results into the document, a little per step: all of it takes longer than a
        // frame's budget. `complete` is set by the last step.
        public IEnumerable<object> Finish()
        {
            foreach (Pair pair in pairs)
            {
                foreach (object step in pair.Mission.Certain ? AddCertain(pair) : AddContested(pair)) yield return step;
            }
            doc.Complete = doc.NotComputed.Count == 0 && doc.Errors.Count == 0;
        }

        private IEnumerable<object> AddCertain(Pair pair)
        {
            double? cost = SpendAt(pair, SpendLevel.Zero);
            bool missing = false;
            foreach (Ref target in pair.Targets)
            {
                if (target == null || !cost.HasValue)
                {
                    missing = true;
                    continue;
                }
                Entry entry = EntryFor(pair.Mission, target);
                entry.Chances.Add(new Chance { Spend = cost.Value, Value = 1 });
                doc.Entries.Add(entry);
                yield return null;
            }
            // Not a row in `not_computed`: a certain mission has no spend levels.
            if (missing) doc.Errors.Add(EntryFor(pair.Mission, null) + ": targets left out, their name or the cost could not be read");
        }

        private IEnumerable<object> AddContested(Pair pair)
        {
            var missing = new int[Levels.Length]; // Targets by level, neither computed nor worked out.
            for (int target = 0; target < pair.Targets.Length; target++)
            {
                Entry entry = EntryFor(pair.Mission, pair.Targets[target]);
                foreach (SpendLevel level in Levels)
                {
                    double? chance = pair.Chances[target][(int)level];
                    if (chance.HasValue) entry.Chances.Add(new Chance { Spend = SpendAt(pair, level).Value, Value = shown(chance.Value) });
                }
                AddWorkedOut(pair, pair.Chances[target], entry.Chances);
                foreach (SpendLevel level in Levels)
                {
                    double? spend = SpendAt(pair, level);
                    if (!entry.Chances.Exists(c => c.Spend == spend)) missing[(int)level]++;
                }
                entry.Chances.Sort((a, b) => a.Spend.CompareTo(b.Spend));
                if (entry.Chances.Count > 0) doc.Entries.Add(entry);
                yield return null;
            }

            foreach (SpendLevel level in Levels)
            {
                if (IsMerged(pair, level)) continue;
                if (missing[(int)level] == 0) continue;
                doc.NotComputed.Add(new NotComputed
                {
                    Councilor = pair.Mission.Councilor,
                    Mission = pair.Mission.Mission,
                    MissionName = pair.Mission.MissionName,
                    SpendLevel = level,
                    TargetsMissing = missing[(int)level],
                });
                yield return null;
            }
        }

        // The slider steps between the levels, where the game's own answers show that the formula holds.
        // Also a level that the sweep did not get to.
        private void AddWorkedOut(Pair pair, double?[] byLevel, List<Chance> chances)
        {
            double?[] spends = pair.Mission.StepSpends;
            if (spends == null) return;

            var known = new double?[spends.Length];
            foreach (SpendLevel level in Levels)
            {
                int step = OddsPlan.SliderStep(level, spends.Length - 1);
                if (!known[step].HasValue) known[step] = byLevel[(int)level];
            }
            if (!known[0].HasValue || !known[spends.Length - 1].HasValue) return;
            double? above = spends.Length > 1 && IsFinite(pair.Mission.SpendAboveStock) ? pair.Mission.SpendAboveStock : null;
            if (!above.HasValue && Array.TrueForAll(known, k => k.HasValue)) return;

            double[] all = SpendFormula.Fill(known, above.HasValue ? 1 : 0);
            if (all == null)
            {
                // Once: it would be the same for many targets.
                if (!notedFormula) noteFailure(new InvalidOperationException("The chances of a mission do not follow the known formula."));
                notedFormula = true;
                return;
            }
            for (int step = 0; step < spends.Length; step++)
            {
                double? spend = spends[step];
                if (known[step].HasValue || !IsFinite(spend) || chances.Exists(c => c.Spend == spend.Value)) continue;
                chances.Add(new Chance { Spend = spend.Value, Value = shown(all[step]), WorkedOut = true });
            }
            if (above.HasValue)
            {
                chances.Add(new Chance { Spend = above.Value, Value = shown(all[spends.Length]), WorkedOut = true, AboveStock = true });
            }
        }

        // The same spend as an earlier level, which stands for both.
        private static bool IsMerged(Pair pair, SpendLevel level)
        {
            double? spend = SpendAt(pair, level);
            if (!spend.HasValue) return false;
            for (SpendLevel earlier = SpendLevel.Zero; earlier < level; earlier++)
            {
                if (SpendAt(pair, earlier) == spend) return true;
            }
            return false;
        }

        // Null when it is unknown or not a finite number.
        private static double? SpendAt(Pair pair, SpendLevel level)
        {
            double? spend = pair.Mission.Spends[(int)level];
            return IsFinite(spend) ? spend : null;
        }

        private static Entry EntryFor(OddsMission mission, Ref target)
        {
            return new Entry
            {
                Councilor = mission.Councilor,
                Mission = mission.Mission,
                MissionName = mission.MissionName,
                Target = target,
                Certain = mission.Certain,
                Resource = mission.Resource,
            };
        }

        private static bool IsNamed(Ref r)
        {
            return r != null && r.Name != null;
        }

        private static bool IsFinite(double? value)
        {
            return value.HasValue && !double.IsNaN(value.Value) && !double.IsInfinity(value.Value);
        }
    }
}
