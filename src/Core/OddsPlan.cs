using System;
using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // In the order they are computed.
    public enum SpendLevel { Zero, Max, Half, Quarter }

    public struct OddsStep
    {
        public int Pair; // Indexes a councilor and mission.
        public int Target;
        public SpendLevel Level;
    }

    public static class OddsPlan
    {
        // The slider step for a level. Steps are not resources: the mission's cost converts them.
        public static int SliderStep(SpendLevel level, int maximum)
        {
            switch (level)
            {
                case SpendLevel.Zero: return 0;
                case SpendLevel.Max: return maximum;
                case SpendLevel.Half: return maximum / 2;
                case SpendLevel.Quarter: return maximum / 4;
                default: throw new ArgumentOutOfRangeException("level");
            }
        }

        // The order of an odds sweep, such that stopping early is still fair to every councilor.
        public static IEnumerable<OddsStep> Order(int[] pairCouncilor, int[] pairTargetCount)
        {
            if (pairCouncilor.Length != pairTargetCount.Length)
            {
                throw new ArgumentException("There must be one target count per councilor and mission pair.");
            }
            return Steps(PairsByCouncilor(pairCouncilor), pairTargetCount);
        }

        // Separate because an iterator would not check its arguments until it is enumerated.
        private static IEnumerable<OddsStep> Steps(List<List<int>> councilors, int[] pairTargetCount)
        {
            for (SpendLevel level = SpendLevel.Zero; level <= SpendLevel.Quarter; level++)
            {
                var turns = new List<IEnumerator<OddsStep>>();
                foreach (List<int> pairs in councilors)
                {
                    turns.Add(CouncilorSteps(pairs, pairTargetCount, level).GetEnumerator());
                }

                while (turns.Count > 0)
                {
                    int i = 0;
                    while (i < turns.Count)
                    {
                        if (turns[i].MoveNext())
                        {
                            yield return turns[i].Current;
                            i++;
                        }
                        else
                        {
                            turns.RemoveAt(i);
                        }
                    }
                }
            }
        }

        private static List<List<int>> PairsByCouncilor(int[] pairCouncilor)
        {
            var councilors = new List<List<int>>();
            var byId = new Dictionary<int, List<int>>();
            for (int pair = 0; pair < pairCouncilor.Length; pair++)
            {
                List<int> pairs;
                if (!byId.TryGetValue(pairCouncilor[pair], out pairs))
                {
                    pairs = new List<int>();
                    byId.Add(pairCouncilor[pair], pairs);
                    councilors.Add(pairs);
                }
                pairs.Add(pair);
            }
            return councilors;
        }

        private static IEnumerable<OddsStep> CouncilorSteps(List<int> pairs, int[] pairTargetCount, SpendLevel level)
        {
            foreach (int pair in pairs)
            {
                for (int target = 0; target < pairTargetCount[pair]; target++)
                {
                    yield return new OddsStep { Pair = pair, Target = target, Level = level };
                }
            }
        }
    }
}
