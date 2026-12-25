using System.Collections.Generic;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // The rows of the "Spend XP" panel of an own councilor. The game makes the list anew on every call
        // and draws nothing, so it is the one that the panel would show. Nothing here buys a row.
        private static List<Augmentation> AugmentationsOf(TICouncilorState own)
        {
            var rows = new List<Augmentation>();
            foreach (CouncilorAugmentationOption option in own.GetCandidateAugmentations())
            {
                rows.Add(new Augmentation
                {
                    Attribute = option.stat == CouncilorAttribute.None ? null : option.stat.ToString(),
                    Gains = option.traitToGain == null ? null : JsonText.Clean(option.traitToGain.displayName),
                    Loses = option.traitToLose == null ? null : JsonText.Clean(option.traitToLose.displayName),
                    Xp = option.XPCost,
                    Cost = CostOf(option.resourceCost, Payments),
                    Affordable = option.CouncilorCanAfford(own),
                });
            }
            return rows;
        }
    }
}
