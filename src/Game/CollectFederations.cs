using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // The nation panel names a federation, its members and its leader for every nation, whatever the
    // player knows of it.
    internal static partial class Collectors
    {
        // From the nations, because the panel can only show a federation that a nation is in.
        private static IEnumerator<object> Federations(SnapshotDoc doc)
        {
            doc.Federations = new List<Federation>();
            TIFederationState[] federations = GameStateManager.AllNations()
                .Where(nation => nation.extant && nation.inFederation).Select(nation => nation.federation).Distinct().ToArray();
            yield return null;
            foreach (TIFederationState federation in federations)
            {
                AddFederation(federation, doc);
                yield return null;
            }
        }

        private static void AddFederation(TIFederationState federation, SnapshotDoc doc)
        {
            // The federation can have ended since the last step.
            if (federation.members.Count == 0) return;
            doc.Federations.Add(new Federation
            {
                Id = (int)federation.ID,
                Name = JsonText.Clean(federation.displayName),
                Leader = RefTo(federation.leadNation),
                Members = Existing(federation.members),
                LeaderCanVeto = federation.hegemonicFederation,
            });
        }

        private static void ReadFederation(TIFactionState player, TINationState nation, Nation record, RecordReads read)
        {
            if (!Reads.Holds(() => nation.inFederation)) return;
            record.Federation = read.Optional("federation", () => new Ref
            {
                Id = (int)nation.federation.ID,
                Name = JsonText.Clean(nation.federation.displayName),
            });
            // What each member gets back from the common pool. The panel shows it only in a federation.
            record.BoostMonthShared = read.Optional("boost_month_shared", () => (double?)nation.boostIncome_month_dekatons);
            record.FundingMonthShared = read.Optional("funding_month_shared", () => (double?)nation.spaceFundingIncome_month);
            // Only the executive can take the nation out.
            if (!Reads.Holds(() => nation.controlPoints.Any(point => point.executive && point.faction == player))) return;
            record.CanLeaveFederation = read.Optional("can_leave_federation", () => (bool?)nation.CanLeaveFederation());
            record.LeaveFederationBlockedBy = read.Optional("leave_federation_blocked_by",
                () => ScreenValues.FailedConditions(nation.CanLeaveFederationFeedback(),
                    Loc.T("UI.Nation.RelationsFeedback", Loc.T("UI.Nation.Fail"))));
        }

        private static Ref RefTo(TINationState nation)
        {
            return new Ref { Id = (int)nation.ID, Name = JsonText.Clean(nation.displayName) };
        }
    }
}
