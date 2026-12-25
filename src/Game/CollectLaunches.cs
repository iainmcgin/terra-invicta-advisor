using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // What the operations of a body's panel cost from Earth. Not `new` operations: the constructor of one
    // that the game does not know yet would add it to the game's templates.
    internal static partial class Collectors
    {
        // `outposts` as OutpostCosts returns it.
        private static List<Launch> LaunchesTo(TIFactionState player, TISpaceBodyState body, List<PlaceCost> outposts)
        {
            var launches = new List<Launch>();
            var probe = (LaunchProbeOperation)OperationsManager.operationsLookup[typeof(LaunchProbeOperation)];
            if (probe.OpVisibleToActor(player, body)) launches.Add(ProbeTo(player, body, probe));
            TIHabModuleTemplate outpost = Founding(typeof(FoundOutpostOperation)).CoreModule(false);
            AddCheapest(player, "outpost", outpost, outposts, launches);
            FoundHabOperation platform = Founding(typeof(FoundPlatformOperation));
            if (platform.OpVisibleToActor(player, body))
            {
                TIHabModuleTemplate core = platform.CoreModule(false);
                AddCheapest(player, "platform", core,
                    CostsAt(player, core, platform.GetPossibleTargets(player, body)), launches);
            }
            return launches;
        }

        private static Launch ProbeTo(TIFactionState player, TISpaceBodyState body, LaunchProbeOperation probe)
        {
            TIResourcesCost cost = probe.EarthCost(player, body);
            var launch = new Launch { Kind = "probe", Cost = CostOf(cost, Payments) };
            // The days depend on how many sites are taken, also by bases that the player does not know of.
            // The screens show it only for a cost that the player can pay.
            if (CanPay(player, cost)) launch.Days = DaysOf(cost);
            return launch;
        }

        private static FoundHabOperation Founding(Type operation)
        {
            return (FoundHabOperation)OperationsManager.operationsLookup[operation];
        }

        // A place where the player can found a hab, and what the core costs there from Earth.
        private sealed class PlaceCost
        {
            public TIGameState Place;
            public TIResourcesCost Cost;
        }

        // For each free site of a surveyed body: the Prospecting tab shows which are free. These are the
        // conditions of OpVisibleToActor, without its question whether any site is free.
        private static List<PlaceCost> OutpostCosts(TIFactionState player, TISpaceBodyState body)
        {
            FoundHabOperation founding = Founding(typeof(FoundOutpostOperation));
            if (body.habSites.Length == 0 || !player.Prospected(body) || !player.EligibleforColonization(body)
                || !TIEffectsState.CheckForAnyEffectInContext(founding.GetRequiredConstructionTechEffectContext(), player))
            {
                return new List<PlaceCost>();
            }
            return CostsAt(player, founding.CoreModule(false), body.habSites.Where(site => site.hab == null));
        }

        // Only `free` may tell of a base that the player does not know of. Every other field, and `errors`, must not.
        private static bool HasKnownBase(TIFactionState player, TIHabSiteState site)
        {
            return Reads.Holds(() => site.hasPlannedOrOperatingBase && player.HasIntelOnSpaceAssetLocation(site.hab));
        }

        // Without the places that the game says are too far for a launch from Earth.
        private static List<PlaceCost> CostsAt(TIFactionState player, TIHabModuleTemplate core, IEnumerable<TIGameState> places)
        {
            return places.Select(place => new PlaceCost { Place = place, Cost = core.CostFromEarth(player, place, false) })
                .Where(item => item.Cost.completionTime_days <= TemplateManager.global.maxHabBoostFromEarthDuration_days).ToList();
        }

        // The lowest cost, as FoundHabOperation.GetDescription finds it for the panel's text.
        private static void AddCheapest(TIFactionState player, string kind, TIHabModuleTemplate core,
            List<PlaceCost> places, List<Launch> launches)
        {
            // OrderBy keeps the order of equal ones.
            PlaceCost lowest = places.OrderBy(item => item.Cost.GetSingleCostValue(FactionResource.Boost)).FirstOrDefault();
            if (lowest == null) return;
            var launch = new Launch { Kind = kind, Cost = CostOf(lowest.Cost, Payments) };
            // The panel's text gives only the cost. The list of targets opens only if the player can pay and has
            // the mission control, and which orbit is the cheapest can hint at a hab that the player does not
            // know of.
            if (CanLaunch(player, core, lowest.Cost))
            {
                launch.To = JsonText.Clean(lowest.Place.displayName);
                launch.Days = DaysOf(lowest.Cost);
            }
            launches.Add(launch);
        }

        private static OutpostPrice OutpostPriceAt(TIFactionState player, TIResourcesCost cost)
        {
            var price = new OutpostPrice { Cost = CostOf(cost, Payments) };
            if (CanLaunch(player, Founding(typeof(FoundOutpostOperation)).CoreModule(false), cost)) price.Days = DaysOf(cost);
            return price;
        }

        private static bool CanLaunch(TIFactionState player, TIHabModuleTemplate core, TIResourcesCost cost)
        {
            return CanPay(player, cost) && HasMissionControlFor(player, core);
        }

        private static bool CanPay(TIFactionState player, TIResourcesCost cost)
        {
            return cost.CanAfford(player, 1f, null, float.PositiveInfinity);
        }

        // The game asks AvailableMissionControl, which refreshes a stale total. This is false instead while one is stale.
        private static bool HasMissionControlFor(TIFactionState player, TIHabModuleTemplate core)
        {
            return !PrivateState.IsIncomeDirty(player, FactionResource.MissionControl)
                && !PrivateState.IsMissionControlUsageDirty(player)
                && ScreenValues.HasMissionControlFor(player.GetMonthlyIncome(FactionResource.MissionControl, true, true),
                    player.missionControlUsage, core.missionControl);
        }

        // The Boost for a tier 1 mine, as IntelSpaceBodyListItemController.SetHabValuesTooltip says it for
        // every body with sites, whatever the player has researched. The screen gives no Money cost there.
        private static double? MineBoost(TIFactionState player, TISpaceBodyState body)
        {
            if (body.habSites.Length == 0) return null;
            var mine = TemplateManager.Find<TIHabModuleTemplate>("OutpostMiningComplex", false);
            float boost = mine.BoostCostFromEarth(body.irradiatedMultiplier, body, player, body, 1f, null);
            return Math.Round((double)boost, 2, MidpointRounding.AwayFromZero);
        }

        private static double DaysOf(TIResourcesCost cost)
        {
            return ScreenValues.Stock(cost.completionTime_days, true);
        }
    }
}
