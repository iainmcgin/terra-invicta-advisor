using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        private static IEnumerator<object> Nations(TIFactionState player, SnapshotDoc doc)
        {
            TINationState[] nations = Reads.List("the list of nations",
                () => (TINationState[])GameStateManager.AllNations().Clone(), doc.Errors);
            foreach (TINationState nation in nations)
            {
                if (Reads.HoldsOrReports("a nation", () => nation.extant, doc.Errors)) AddNation(player, nation, doc);
                yield return null;
            }
        }

        private static void AddNation(TIFactionState player, TINationState nation, SnapshotDoc doc)
        {
            var record = new Nation();
            var read = new RecordReads(record, doc.Errors);
            record.Id = read.Required("id", () => (int)nation.ID);
            record.Name = read.Required("name", () => JsonText.Clean(nation.displayName));
            record.Gdp = read.Required("gdp", () => nation.GDP);
            record.PerCapitaGdp = read.Required("per_capita_gdp", () => nation.perCapitaGDP);
            record.Population = read.Required("population", () => nation.population);
            record.Democracy = read.Required("democracy", () => nation.democracy);
            record.Education = read.Required("education", () => nation.education);
            record.Inequality = read.Required("inequality", () => nation.inequality);
            record.Cohesion = read.Required("cohesion", () => nation.cohesion);
            record.Unrest = read.Required("unrest", () => nation.unrest);
            // As the unrest tooltip rounds them. The change is what the game adds at the start of a month.
            record.UnrestRestValue = read.Optional("unrest_rest_value",
                () => (double?)ScreenValues.Stock(nation.unrestRestState, true));
            record.UnrestChangeMonth = read.Optional("unrest_change_month",
                () => (double?)ScreenValues.Stock(nation.GetMonthlyUnrestMovement(), true));
            record.Sustainability = read.Required("sustainability",
                () => ScreenValues.Sustainability(TINationState.SustainabilityValueForDisplay(nation.sustainability)));
            // No military is a fact the player can see, so that null is not listed as unknown.
            record.MilitaryTech = read.Optional("military_tech",
                () => nation.military ? (double?)nation.militaryTechLevel : null);
            record.ControlPointCost = read.Optional("control_point_cost",
                () => (double?)nation.ControlPointMaintenanceCost);
            record.NuclearWeapons = read.Required("nuclear_weapons", () => nation.numNuclearWeapons);
            record.Armies = read.Required("armies", () => nation.numStandardArmies);
            record.ResearchMonth = read.Optional("research_month", () => (double?)nation.research_month);
            // Without arguments it only returns the stored number. The overload with a faction works it out.
            record.InvestmentPointsMonth = read.Optional("investment_points_month",
                () => (double?)ScreenValues.Hundredths(nation.BaseInvestmentPoints_month()));
            record.BoostMonth = read.Required("boost_month", () => nation.currentBoost_month);
            record.FundingMonth = read.Required("funding_month", () => nation.spaceFunding_month);
            record.MissionControl = read.Required("mission_control", () => nation.currentMissionControl);
            record.FundingLimitMonth = read.Optional("funding_limit_month", () => (double?)(nation.maxFunding_year / 12));
            record.Regions = read.Optional("regions", () => nation.regions.Select(region => region.templateName).ToList());
            record.Navies = read.Optional("navies", () => (int?)nation.numNavies);
            record.NaviesMax = read.Optional("navies_max", () => (int?)nation.maxNavies);
            ReadFederation(player, nation, record, read);
            // The getter throws for a nation without control points.
            record.ExecutiveFaction = read.Optional("executive_faction",
                () => nation.controlPoints.Count == 0 ? null : RefTo(nation.executiveFaction));
            ShownPriority[] shown = Reads.List("the national priorities of a nation", () => ShownPriorities(nation), doc.Errors);
            record.ControlPoints = read.Required("control_points", () => ControlPoints(nation, shown));
            ReadPotential(nation, shown, record, read);
            record.DirectInvestmentLimit = read.Optional("direct_investment_limit", () => (int?)nation.MaxAnnualDirectInvestIPs);
            record.DirectInvestmentLeft = read.Optional("direct_investment_left",
                () => (int?)nation.MaxDirectInvestIPsRemainingThisYear());
            // The screen has the prices for every nation. Some twenty prices for each would make the file
            // and the pass much longer, so only where the player has a say.
            record.DirectInvestment = read.Gated("direct_investment",
                () => shown.Length > 0 && nation.controlPoints.Any(point => point.faction == player),
                () => InvestmentPrices(player, nation, shown));
            record.PublicOpinion = read.Required("public_opinion", () => PublicOpinion(nation));
            record.Wars = read.Required("wars", () => Existing(nation.wars));
            record.Allies = read.Required("allies", () => Existing(nation.allies));
            record.Rivals = read.Required("rivals", () => Existing(nation.rivals));
            if (!read.Broken) doc.Nations.Add(record);
        }

        private static void ReadPotential(TINationState nation, ShownPriority[] shown, Nation record, RecordReads read)
        {
            // Without the list, "no space program" and "no progress" would be false.
            if (shown.Length == 0)
            {
                read.Hide("space_program");
                read.Hide("priority_progress");
                return;
            }
            record.PriorityProgress = read.Optional("priority_progress", () => ProgressOf(nation, shown));
            // The Boost priority is valid only with a space program of the nation or of its federation. Its
            // row gives the gain as a range per year (NationInfoController.PrioritySummaryString).
            record.SpaceProgram = shown.Any(priority => priority.Type == PriorityType.LaunchFacilities);
            if (record.SpaceProgram != true) return;
            record.BoostPerCompletion = read.Optional("boost_per_completion", () => (double?)BoostGain(nation.BoostGainHigh()));
            record.BoostPerCompletionLow = read.Optional("boost_per_completion_low", () =>
            {
                double low = BoostGain(nation.BoostGainLow());
                return low == record.BoostPerCompletion ? null : (double?)low;
            });
        }

        private static double BoostGain(float perYear)
        {
            return Math.Round((double)perYear / 12, 5);
        }

        private static Dictionary<string, double> ProgressOf(TINationState nation, ShownPriority[] shown)
        {
            var progress = new Dictionary<string, double>();
            foreach (ShownPriority priority in shown)
            {
                double points = Math.Round((double)nation.GetAccumulatedInvestmentPoints(priority.Type), 2);
                if (points > 0) progress[priority.Name] = points;
            }
            return progress;
        }

        // One that fails drops the whole nation, because a shorter list would be wrong about who controls it.
        private static List<ControlPoint> ControlPoints(TINationState nation, ShownPriority[] shown)
        {
            var points = new List<ControlPoint>();
            foreach (TIControlPoint point in nation.controlPoints)
            {
                points.Add(new ControlPoint
                {
                    Faction = RefTo(point.faction),
                    Type = point.controlPointType.ToString(),
                    Executive = point.executive,
                    Defended = point.defended,
                    BenefitsDisabled = point.benefitsDisabled,
                    DisabledUntil = point.benefitsDisabled && point.faction != null ? DateOf(() => point.crackdownExpiration) : null,
                    DefendedUntil = point.defended && point.faction != null ? DateOf(() => point.defendExpiration) : null,
                    // Without the list, "no weights" would be false.
                    Priorities = shown.Length == 0 ? null : Reads.OrNull(() => Priorities(point, shown)),
                });
            }
            return points;
        }

        // The rows of the nation screen's priority list (NationInfoController.UpdatePriorityList).
        private static ShownPriority[] ShownPriorities(TINationState nation)
        {
            return Enums.PriorityTypes.Where(priority => nation.ValidPriority(priority))
                .Select(priority => new ShownPriority
                {
                    Type = priority,
                    Name = JsonText.Clean(Loc.T("UI.Nation.Priority_" + priority.ToString())),
                }).ToArray();
        }

        // So that the name is looked up once per nation, not for each control point.
        private sealed class ShownPriority
        {
            public PriorityType Type;
            public string Name;
        }

        // The list shows every control point's weights, whoever holds it. `false` because `shown` has
        // only valid priorities.
        private static Dictionary<string, double> Priorities(TIControlPoint point, ShownPriority[] shown)
        {
            var weights = new Dictionary<string, double>();
            foreach (ShownPriority priority in shown)
            {
                int weight = point.GetControlPointPriority(priority.Type, false);
                if (weight != 0) weights[priority.Name] = weight;
            }
            return weights;
        }

        // The rows of the direct investment panel, with its price for one point (DirectInvestPriorityListItem.UpdateDIData).
        private static List<InvestmentPrice> InvestmentPrices(TIFactionState player, TINationState nation, ShownPriority[] shown)
        {
            var prices = new List<InvestmentPrice>();
            foreach (ShownPriority priority in shown)
            {
                if (!TINationState.EverAllowedForDirectInvest(priority.Type)) continue;
                int most;
                bool can = nation.CanDirectInvest(player, priority.Type, out most);
                TIResourcesCost cost = nation.InvestmentPointDirectPurchasePrice(priority.Type, player);
                var price = new InvestmentPrice { Priority = priority.Name, CanBuy = can ? most : 0 };
                foreach (FactionResource resource in InvestmentResources)
                {
                    float amount = cost.GetSingleCostValue(resource);
                    if (amount > 0) price.Cost[resource.ToString()] = ScreenValues.Stock(amount, true);
                }
                prices.Add(price);
            }
            return prices;
        }

        // The only ones that InvestmentPointDirectPurchasePrice asks for.
        private static readonly FactionResource[] InvestmentResources =
        {
            FactionResource.Money, FactionResource.Influence, FactionResource.Operations,
        };

        private static Dictionary<string, double> PublicOpinion(TINationState nation)
        {
            var opinion = new Dictionary<string, double>();
            foreach (TIFactionIdeologyTemplate ideology in GameStateManager.ActiveHumanIdeologies())
            {
                string name = ideology.ideology == FactionIdeology.Undecided
                    ? "Undecided"
                    : FactionName(TIFactionIdeologyTemplate.GetFactionByIdeology(ideology.ideology));
                opinion[name] = ScreenValues.WholePercent(nation.GetPublicOpinionOfFaction(ideology.ideology));
            }
            return opinion;
        }

        // The screen leaves out nations that no longer exist.
        private static List<Ref> Existing(List<TINationState> nations)
        {
            var refs = new List<Ref>();
            foreach (TINationState nation in nations)
            {
                if (nation.extant) refs.Add(RefTo(nation));
            }
            return refs;
        }
    }
}
