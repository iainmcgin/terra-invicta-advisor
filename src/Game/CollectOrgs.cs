using System;
using System.Collections.Generic;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // What the org screens list for the player: their market, their pool of orgs without a councilor, and
    // the orgs of their councilors. Then what other screens show of the orgs of other factions.
    // TIOrgState.description makes the text that says what each one does, the same for all of them.
    internal static partial class Collectors
    {
        private static readonly FactionResource[] Payments =
        {
            FactionResource.Money, FactionResource.Influence, FactionResource.Operations, FactionResource.Boost,
        };

        private static IEnumerator<object> Orgs(TIFactionState player, SnapshotDoc doc)
        {
            doc.Orgs = new List<Org>();
            TIOrgState[] market = player.availableOrgs.ToArray();
            TIOrgState[] pool = player.unassignedOrgs.ToArray();
            TICouncilorState[] councilors = player.councilors.ToArray();
            yield return null;

            // An org can be sold or given away between two steps.
            foreach (TIOrgState org in market)
            {
                if (player.availableOrgs.Contains(org)) AddOrg(OwnOrg(player, org, "market", doc.Errors), doc);
                yield return null;
            }
            foreach (TIOrgState org in pool)
            {
                if (player.unassignedOrgs.Contains(org)) AddOrg(OwnOrg(player, org, "pool", doc.Errors), doc);
                yield return null;
            }
            foreach (TICouncilorState councilor in councilors)
            {
                foreach (TIOrgState org in councilor.orgs.ToArray())
                {
                    if (councilor.faction == player && councilor.orgs.Contains(org)) AddOrg(HeldOrg(org, councilor, true, doc.Errors), doc);
                    yield return null;
                }
            }
        }

        private static void AddOrg(Org record, SnapshotDoc doc)
        {
            if (record != null) doc.Orgs.Add(record);
        }

        // An org in the player's market or pool. Null, here and from HeldOrg and TheirPoolOrg: left out.
        internal static Org OwnOrg(TIFactionState player, TIOrgState org, string place, List<string> errors)
        {
            return ReadOrg(org, place, errors, (record, read) =>
            {
                record.Cost = read.Optional("cost",
                    () => CostOf(place == "pool" ? org.GetTransferCost() : org.GetPurchaseCost(player), Payments));
                record.CanTake = read.Optional("can_take", () => WhoCanTake(player, org));
            });
        }

        // `named`: the player can see who `holder` is and that they have it.
        internal static Org HeldOrg(TIOrgState org, TICouncilorState holder, bool named, List<string> errors)
        {
            return ReadOrg(org, "councilor", errors, (record, read) =>
            {
                record.Councilor = read.Gated("councilor", () => named, () => RefTo(holder));
                record.Active = read.Optional("active", () => (bool?)org.applyingBonuses);
            });
        }

        // An org in the pool of another faction.
        internal static Org TheirPoolOrg(TIOrgState org, List<string> errors)
        {
            return ReadOrg(org, "pool", errors, (record, read) => { });
        }

        private static Org ReadOrg(TIOrgState org, string place, List<string> errors, Action<Org, RecordReads> placed)
        {
            var record = new Org { Place = place };
            var read = new RecordReads(record, errors);
            record.Id = read.Required("id", () => (int)org.ID);
            record.Name = read.Required("name", () => JsonText.Clean(org.displayName));
            record.Tier = read.Required("tier", () => org.tier);
            placed(record, read);
            record.MonthlyIncome = read.Optional("monthly_income", () => NotZero(
                new KeyValuePair<string, double>("Money", org.adjustedIncomeMoney_month),
                new KeyValuePair<string, double>("Influence", org.adjustedIncomeInfluence_month),
                new KeyValuePair<string, double>("Operations", org.adjustedIncomeOps_month),
                new KeyValuePair<string, double>("Boost", org.adjustedIncomeBoost_month),
                new KeyValuePair<string, double>("Research", org.adjustedIncomeResearch_month),
                new KeyValuePair<string, double>("MissionControl", org.incomeMissionControl),
                new KeyValuePair<string, double>("Projects", org.projectCapacityGranted)));
            record.Attributes = read.Optional("attributes", () => NotZero(
                new KeyValuePair<string, double>("Persuasion", org.persuasion),
                new KeyValuePair<string, double>("Investigation", org.investigation),
                new KeyValuePair<string, double>("Espionage", org.espionage),
                new KeyValuePair<string, double>("Command", org.command),
                new KeyValuePair<string, double>("Administration", org.administration),
                new KeyValuePair<string, double>("Science", org.science),
                new KeyValuePair<string, double>("Security", org.security)));
            record.PriorityBonuses = read.Optional("priority_bonuses", () => NotZero(
                Percent("Economy", org.economyBonus), Percent("Welfare", org.welfareBonus),
                Percent("Environment", org.environmentBonus), Percent("Knowledge", org.knowledgeBonus),
                Percent("Government", org.governmentBonus), Percent("Unity", org.unityBonus),
                Percent("Oppression", org.oppressionBonus), Percent("Funding", org.spaceDevBonus),
                Percent("Spoils", org.spoilsBonus), Percent("Boost", org.spaceflightBonus),
                Percent("MissionControl", org.MCBonus), Percent("Military", org.militaryBonus)));
            record.ResearchBonuses = read.Optional("research_bonuses", () => ResearchBonuses(org));
            record.MiningBonus = read.Optional("mining_bonus", () => (double?)ScreenValues.WholePercent(org.miningBonus));
            record.Missions = read.Optional("missions", () => Names(org.missionsGranted, m => m.displayName));
            record.Project = read.Optional("project",
                () => org.projectGranted == null ? null : JsonText.Clean(org.projectGranted.displayName));
            record.RequiresTraits = read.Optional("requires_traits", () => Names(org.requiredOwnerTraits, t => t.displayName));
            record.ProhibitsTraits = read.Optional("prohibits_traits", () => Names(org.prohibitedOwnerTraits, t => t.displayName));
            record.RequiresNation = read.Optional("requires_nation",
                () => org.requiresNationInterest && org.homeNation != null ? JsonText.Clean(org.homeNation.displayName) : null);
            return read.Broken ? null : record;
        }

        private static Ref RefTo(TICouncilorState known)
        {
            return new Ref { Id = (int)known.ID, Name = JsonText.Clean(known.displayName) };
        }

        // OrgItemView.IsAssignable, which dims an org that the selected councilor cannot take. Its
        // third condition is the price, which the reader can compare with the stockpile.
        private static List<Ref> WhoCanTake(TIFactionState player, TIOrgState org)
        {
            var able = new List<Ref>();
            foreach (TICouncilorState councilor in player.councilors)
            {
                if (org.CouncilorCanAcquire(councilor) && councilor.SufficientCapacityForOrg(org)) able.Add(RefTo(councilor));
            }
            return able;
        }

        private static Dictionary<string, double> ResearchBonuses(TIOrgState org)
        {
            var bonuses = new Dictionary<string, double>();
            foreach (TechBonus bonus in org.techBonuses)
            {
                double percent = ScreenValues.WholePercent(bonus.bonus);
                if (percent != 0) bonuses[bonus.category.ToString()] = percent;
            }
            return bonuses;
        }

        private static Dictionary<string, double> CostOf(TIResourcesCost cost, FactionResource[] resources)
        {
            var amounts = new Dictionary<string, double>();
            foreach (FactionResource resource in resources)
            {
                double amount = ScreenValues.Stock(cost.GetSingleCostValue(resource), true);
                if (amount != 0) amounts[resource.ToString()] = amount;
            }
            return amounts;
        }

        private static KeyValuePair<string, double> Percent(string name, float fraction)
        {
            return new KeyValuePair<string, double>(name, ScreenValues.WholePercent(fraction));
        }

        private static Dictionary<string, double> NotZero(params KeyValuePair<string, double>[] values)
        {
            var map = new Dictionary<string, double>();
            foreach (KeyValuePair<string, double> item in values)
            {
                if (item.Value != 0) map[item.Key] = item.Value;
            }
            return map;
        }
    }
}
