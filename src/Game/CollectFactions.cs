using System;
using System.Collections.Generic;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // What the faction panel shows as a stock. Antimatter and Exotics have a condition of their own.
        private static readonly FactionResource[] Stocks =
        {
            FactionResource.Money, FactionResource.Influence, FactionResource.Operations, FactionResource.Boost,
            FactionResource.Water, FactionResource.Volatiles, FactionResource.Metals, FactionResource.NobleMetals,
            FactionResource.Fissiles,
        };

        private const string NotReady = "some of your incomes were not ready";

        private static IEnumerator<object> Factions(TIFactionState player, SnapshotDoc doc)
        {
            TIFactionState[] factions = Reads.List("the list of factions",
                () => (TIFactionState[])GameStateManager.AllFactions().Clone(), doc.Errors);
            foreach (TIFactionState faction in factions)
            {
                AddFaction(player, faction, doc);
                yield return null;
            }
        }

        private static void AddFaction(TIFactionState player, TIFactionState faction, SnapshotDoc doc)
        {
            var record = new Faction();
            var read = new RecordReads(record, doc.Errors);
            record.Id = read.Required("id", () => (int)faction.ID);
            record.Name = read.Required("name", () => FactionName(faction));
            record.IsPlayer = read.Required("is_player", () => faction.isActivePlayer);
            record.IsAlien = read.Required("is_alien", () => faction.IsAlienFaction);

            // FactionView does not know that aliens and defeated factions have no panel. For the
            // player it can return an empty list, so the player's own values are read directly.
            bool own = Reads.Holds(() => faction == player);
            Func<FactionView> view = () => player.GetViewofFaction(faction); // Called inside the reads that need it.
            Func<bool> hasPanel = () => !faction.IsAlienFaction && !faction.defeated;
            Func<bool> resources = () => own
                || (hasPanel() && player.GetIntel(faction) >= TemplateManager.global.intelToSeeFactionResources);
            Func<bool> projects = () => own
                || (hasPanel() && player.GetHighestIntel(faction) >= TemplateManager.global.intelToSeeFactionProjects);
            Func<bool> objectives = () => own
                || (hasPanel() && player.GetIntel(faction) >= TemplateManager.global.intelToSeeFactionObjectives);

            if (Reads.Holds(resources))
            {
                record.Resources = Amounts("resources", faction, read, r => true, null,
                    r => own ? faction.GetCurrentResourceAmount(r)
                        : ScreenValues.Stock(faction.GetCurrentResourceAmount(r), r == FactionResource.Antimatter));
            }
            else
            {
                read.Hide("resources");
            }

            if (Reads.Holds(resources))
            {
                record.MonthlyIncome = IncomeOf(faction, own, read);
            }
            else
            {
                read.Hide("monthly_income");
            }
            ReadMissionControl(faction, resources, record, read);

            // The two numbers of the top bar (GeneralControlsController.ControlPointMaintenanceString).
            // Neither reads an income, so the mod is not the first to refresh one. The argument leaves out
            // the points with disabled benefits, as the top bar does.
            record.ControlPointCapacity = read.Gated("control_point_capacity", () => own,
                () => (double?)faction.GetControlPointMaintenanceFreebieCap());
            record.ControlPointUse = read.Gated("control_point_use", () => own,
                () => (double?)faction.GetBaselineControlPointMaintenanceCost(false));

            record.CurrentProjects = read.Gated("current_projects", projects,
                () => StartedProjects(own ? faction.currentProjectProgress : view().currentProjectProgress));
            record.CompletedProjects = read.Gated("completed_projects", projects,
                () => Sorted(Names(own ? faction.completedProjectsDistinct : view().completedProjectsDistinct, p => p.dataName)));
            // When this is empty the panel shows the victory objective, whatever the intel. That is not exported.
            record.Objectives = read.Gated("objectives", objectives,
                () => Names(own
                    ? faction.GetObjectivesByTypeAndStatus(ObjectiveType.Campaign, ObjectiveStatus.Unlocked)
                    : view().GetObjectives(ObjectiveType.Campaign, ObjectiveStatus.Unlocked), o => o.displayName(faction)));

            if (!own) record.Treaties = read.Gated("treaties", hasPanel, () => TreatiesOf(player, faction));

            if (!read.Broken) doc.Factions.Add(record);
        }

        // The arguments return the cached income. Without them the game recalculates it and can raise an event.
        // After a load every cached income is 0 (TIFactionState.PostGlobalGameStateCreateInit_2) until
        // the game asks for it, so a stale one is left out. The top bar asks for the player's. The midnight
        // update asks for the others, so after a load they are missing until the next day. Working out the sum
        // here would write to the game: its habs reach GetMissionControlUsage, which stores.
        private static Dictionary<string, double> IncomeOf(TIFactionState faction, bool own, RecordReads read)
        {
            string notReady = own ? NotReady : null;
            Func<double, double> asShown = amount => own ? amount : ScreenValues.Stock((float)amount, true);
            Dictionary<string, double> income = Amounts("monthly_income", faction, read,
                r => !PrivateState.IsIncomeDirty(faction, r), notReady, r => asShown(faction.GetMonthlyIncome(r, true, true)));
            // GetYearlyIncome never marks Research as clean: it stores a new value on each read by the
            // top bar or at midnight. Only the 0 from the load can be wrong, and a real 0 looks the same.
            AddAmount(income, "monthly_income", FactionResource.Research, () => true, read,
                r => faction.GetMonthlyIncome(FactionResource.Research, true, true) != 0f, notReady,
                r => asShown(faction.GetMonthlyIncome(r, true, true)));
            return income;
        }

        // While the game is paused, nothing refreshes the stored totals of another faction until the
        // player opens its panel. The panel then shows what these calls give.
        private static void ReadMissionControl(TIFactionState faction, Func<bool> resources, Faction record, RecordReads read)
        {
            record.MissionControlUsed = read.Gated("mission_control_used", resources,
                () => (double?)(PrivateState.IsMissionControlUsageDirty(faction)
                    ? MissionControlUsage(faction) : faction.missionControlUsage));
            record.MissionControlCapacity = read.Gated("mission_control_capacity", resources,
                () => (double?)(PrivateState.IsIncomeDirty(faction, FactionResource.MissionControl)
                    ? faction.GetMaxMissionControl() : faction.GetMonthlyIncome(FactionResource.MissionControl, true, true)));
        }

        // The sum in TIFactionState.GetMissionControlUsage, which also stores it and can raise an event.
        private static float MissionControlUsage(TIFactionState faction)
        {
            return faction.GetMissionControlRequirementFromShips() + faction.GetMissionControlRequirementFromHabs(true)
                + faction.GetMissionControlFromRefits();
        }

        private static Dictionary<string, double> Amounts(string map, TIFactionState faction, RecordReads read,
            Func<FactionResource, bool> ready, string notReady, Func<FactionResource, double> amount)
        {
            var amounts = new Dictionary<string, double>();
            foreach (FactionResource stock in Stocks) AddAmount(amounts, map, stock, () => true, read, ready, notReady, amount);
            AddAmount(amounts, map, FactionResource.Antimatter,
                () => TIEffectsState.CheckForAnyEffectInContext(Context.CanAmassAntimatter, faction), read, ready, notReady, amount);
            AddAmount(amounts, map, FactionResource.Exotics,
                () => TIEffectsState.CheckForAnyEffectInContext(Context.CanAmassExotics, faction), read, ready, notReady, amount);
            return amounts;
        }

        // Leaves a hidden, stale or failed key out, and lists it as unknown.
        private static void AddAmount(Dictionary<string, double> amounts, string map, FactionResource resource,
            Func<bool> shown, RecordReads read, Func<FactionResource, bool> ready, string notReady, Func<FactionResource, double> amount)
        {
            string key = resource.ToString();
            double? value = read.GatedWhenReady(map + "." + key, shown, () => ready(resource), notReady,
                () => (double?)amount(resource));
            if (value.HasValue) amounts.Add(key, value.Value);
        }

        // The game's list is in the order of completion, which the panel does not say.
        private static List<string> Sorted(List<string> names)
        {
            names.Sort(StringComparer.Ordinal);
            return names;
        }

        private static List<string> StartedProjects(List<ProjectProgress> projects)
        {
            var started = new List<string>();
            foreach (ProjectProgress project in projects)
            {
                if (project.accumulatedResearch > 0) started.Add(project.projectTemplate.dataName);
            }
            return started;
        }
    }
}
