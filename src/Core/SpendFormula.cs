using System;

namespace TerraInvictaAdvisor.Core
{
    // Works out the chances of the slider steps that a sweep does not ask the game for. From the
    // bytecode of game version 1.0.65:
    //
    // - TIMissionResolution_Contested.GetSuccessChance: with the attack ahead by d, the chance is
    //   1 - 0.5 * 0.775^d, and 0.5 * 0.775^-d when d is negative.
    // - TIMissionModifier_ResourceSpent.GetModifier is the only part of d that depends on the spend. It
    //   is 1 + log2(spend) in units of the cost, and TIMissionCost_Bonus.GetCost(step) is
    //   2^(step - 1) units. So each step adds exactly 1.
    //
    // Every chance that the game did work out has to agree with it, so a mission or a game version
    // that does it differently gets no such steps instead of wrong ones.
    public static class SpendFormula
    {
        private const double Even = 0.5;
        private const double Shrink = 0.7749999761581421; // The game's 0.775f.
        private const double Tolerance = 1e-4; // Far above the noise of single precision, far below a percent.

        // `known` is by slider step, null where the game was not asked, and holds chances before they
        // are cut to two decimals. Returns all steps, and `more` after the last, or null when the formula cannot
        // be used.
        public static double[] Fill(double?[] known, int more = 0)
        {
            int last = known.Length - 1;
            if (last < 1 || !known[0].HasValue || !known[last].HasValue) return null;

            double lead = LeadOf(known[0].Value);
            if (double.IsNaN(lead)) return null;

            var all = new double[known.Length + more];
            for (int step = 0; step < all.Length; step++)
            {
                all[step] = ChanceAt(lead + step);
                // Written so that a chance that is not a number fails.
                if (step <= last && known[step].HasValue && !(Math.Abs(all[step] - known[step].Value) <= Tolerance)) return null;
            }
            return all;
        }

        private static double ChanceAt(double lead)
        {
            double tail = Even * Math.Pow(Shrink, Math.Abs(lead));
            return lead >= 0 ? 1 - tail : tail;
        }

        // Not a number for what ChanceAt never returns. 0 is what the game answers for a target that it
        // refuses. At 1 the lead is only known to be large: infinity gives 1 for every step.
        private static double LeadOf(double chance)
        {
            if (!(chance > 0 && chance <= 1)) return double.NaN;
            double tail = chance < Even ? chance : 1 - chance;
            double distance = Math.Log(tail / Even) / Math.Log(Shrink);
            return chance < Even ? -distance : distance;
        }
    }
}
