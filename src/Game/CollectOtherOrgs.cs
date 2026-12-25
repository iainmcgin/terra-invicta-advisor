using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // The orgs of other factions, from the two places that show them outside a trade: the panel of a
    // councilor, and the targets of a mission that takes orgs. The game's search never finds them
    // (docs/visibility.md, "Orgs of other factions").
    internal static partial class Collectors
    {
        // A list that lacks one of its orgs would say that the org is not theirs any more. So if one cannot be
        // read, all of that councilor or pool are left out, and their list in the snapshot is `unknown`.
        private static IEnumerator<object> OtherOrgs(TIFactionState player, SnapshotDoc doc)
        {
            doc.OtherOrgs = new List<OtherOrg>();
            TIFactionState[] others = GameStateManager.AllFactions().Where(f => f != player).ToArray();
            foreach (TICouncilorState councilor in others.SelectMany(f => f.councilors).ToArray())
            {
                Councilor record = doc.Councilors.FirstOrDefault(c => c.Id == (int)councilor.ID);
                if (record == null || record.Orgs == null) continue;
                var found = new List<OtherOrg>();
                bool complete = Reads.Holds(() => ShowsOrgs(player, councilor));
                foreach (TIOrgState org in complete ? player.GetViewofCouncilor(councilor).orgs.ToArray() : new TIOrgState[0])
                {
                    // Either can change between two steps.
                    complete = complete && Reads.Holds(() => ShowsOrgs(player, councilor));
                    if (!complete) break;
                    if (councilor.orgs.Contains(org))
                    {
                        complete = Add(found, councilor.faction, "councilor_panel", HeldOrg(org, councilor, true, doc.Errors));
                    }
                    yield return null;
                }
                if (complete)
                {
                    doc.OtherOrgs.AddRange(found);
                }
                else
                {
                    record.Orgs = null;
                    new RecordReads(record, doc.Errors).Hide("orgs");
                }
            }

            TICouncilorState[] takers = player.councilors.Where(own => Reads.Holds(() => TakesOrgs(player, own))).ToArray();
            yield return null;
            foreach (TIFactionState other in others)
            {
                Faction record = doc.Factions.FirstOrDefault(f => f.Id == (int)other.ID);
                if (record == null) continue;
                var found = new List<OtherOrg>();
                bool complete = ListsPool(player, other, takers);
                foreach (TIOrgState org in complete ? other.unassignedOrgs.ToArray() : new TIOrgState[0])
                {
                    complete = ListsPool(player, other, takers);
                    if (!complete) break;
                    if (other.unassignedOrgs.Contains(org))
                    {
                        bool? listed = Reads.AnyHolds(takers, own => IsTarget(player, own, org));
                        if (listed == null) Reads.ReportOnce("the orgs that can be taken over could not all be read", doc.Errors);
                        complete = listed != null
                            && (!listed.Value || Add(found, other, "takeover_targets", TheirPoolOrg(org, doc.Errors)));
                        if (!complete) break;
                    }
                    yield return null;
                }
                if (complete)
                {
                    doc.OtherOrgs.AddRange(found);
                    record.PoolOrgs = found.Select(o => o.Org.Name).ToList();
                }
                else
                {
                    new RecordReads(record, doc.Errors).Hide("pool_orgs");
                }
            }
        }

        // False: the org could not be read, and the reason is in `errors`.
        private static bool Add(List<OtherOrg> found, TIFactionState owner, string seenIn, Org org)
        {
            if (org == null) return false;
            found.Add(new OtherOrg { Faction = RefTo(owner), SeenIn = seenIn, Org = org });
            return true;
        }

        // The conditions of `councilors[].orgs`.
        private static bool ShowsOrgs(TIFactionState player, TICouncilorState councilor)
        {
            return InSnapshot(player, councilor) && NamesOrgsOf(player, councilor);
        }

        internal static bool NamesOrgsOf(TIFactionState player, TICouncilorState councilor)
        {
            return councilor.faction == player
                || (player.HasIntelOnCouncilorBasicData(councilor) && player.HasIntelOnCouncilorDetails(councilor));
        }

        // Whether the councilor's button for such a mission can work: CouncilorMissionButtonController.SetMissionData
        // asks CanAfford. That tests only a flat cost, and Hostile Takeover has none, so there it always holds.
        private static bool TakesOrgs(TIFactionState player, TICouncilorState own)
        {
            return own.active && own.GetPossibleMissionList(true, true, true, null, false)
                .Any(m => m.target is TIMissionTarget_Org && m.CanAfford(player, own));
        }

        private static bool ListsPool(TIFactionState player, TIFactionState other, TICouncilorState[] takers)
        {
            return takers.Any(own => Reads.Holds(() => own.OnEarth)) && Reads.Holds(() => ShowsPool(player, other));
        }

        // Whether the mission lists an org of a pool: TIMissionTarget_Org.GetAllPotentialTargets, and
        // TIMissionCondition_TargetInRange for an org with no councilor. A trait can forbid the councilor a nation.
        private static bool IsTarget(TIFactionState player, TICouncilorState own, TIOrgState org)
        {
            string reason;
            return org.IsEligibleForFaction(player) && own.OnEarth && org.homeRegion != null
                && own.ValidDestination(org.homeRegion, out reason);
        }

        // FactionView.knownUnassignedOrgsPool, which cannot tell "hidden" from "none". A permanent ally and the
        // aliens are no targets.
        private static bool ShowsPool(TIFactionState player, TIFactionState other)
        {
            return !other.IsAlienFaction && !player.permanentAlly(other)
                && (player.GetIntel(other) >= TemplateManager.global.intelToSeeFactionUnassignedOrgs
                    || other.councilors.Any(c => player.HasIntelOnCouncilorDetails(c)));
        }
    }
}
