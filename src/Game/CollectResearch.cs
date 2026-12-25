using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // The research screen has six slots: three for global techs, then three for the player's projects.
        private const int TechSlots = 3;
        private const int AllSlots = 6;

        // The game's: the constant in GeneralControlsController.RefreshAlienThreatPanel, 0x2229a2 (1.0.65).
        private const float DetectionToSeeThreat = 3;

        private static IEnumerator<object> Techs(TIFactionState player, SnapshotDoc doc)
        {
            for (int i = 0; i < TechSlots; i++)
            {
                int slot = i;
                TechProgress[] found = Reads.List("a global research slot",
                    () => new[] { GameStateManager.GlobalResearch().GetTechProgress(slot) }, doc.Errors);
                foreach (TechProgress progress in found) AddTech(player, slot, progress, doc);
                yield return null;
            }

            IEnumerator<object> finished = DataNames("the list of finished techs",
                () => TIGlobalResearchState.FinishedTechs().ToArray(), doc.Research.FinishedTechs, doc.Errors);
            while (finished.MoveNext()) yield return null;
        }

        private static void AddTech(TIFactionState player, int slot, TechProgress progress, SnapshotDoc doc)
        {
            if (progress == null) return;
            var record = new Tech();
            var read = new RecordReads(record, doc.Errors);
            TITechTemplate tech = read.Required("template", () => progress.techTemplate);
            if (tech == null) return;
            record.DataName = read.Required("data_name", () => tech.dataName);
            record.Name = read.Required("name", () => JsonText.Clean(tech.displayName));
            record.Progress = read.Required("progress", () => progress.accumulatedResearch);
            record.Cost = read.Required("cost", () => tech.GetResearchCost(player));
            record.Leader = read.Optional("leader", () => RefTo(LeaderOf(slot, progress)));
            record.Contributions = Reads.OrNull(() => ContributionsTo(progress));
            record.MyWeight = WeightOf(player, slot);
            record.MyShare = ShareOf(player, slot);
            if (!read.Broken) doc.Research.Techs.Add(record);
        }

        // The panel lists every faction in the dictionary, also with 0 (FactionContributionListItemController).
        private static Dictionary<string, double> ContributionsTo(TechProgress progress)
        {
            var points = new Dictionary<string, double>();
            foreach (KeyValuePair<TIFactionState, float> item in progress.factionContributions)
            {
                points[FactionName(item.Key)] = ScreenValues.Whole(item.Value);
            }
            return points;
        }

        // The coloured bars of the panel, 0 to 3.
        private static double? WeightOf(TIFactionState player, int slot)
        {
            return Reads.NumberOrNull(() => player.GetResearchPriority(slot));
        }

        // The percentage beside them. The points per day in the same line are not exported: they come
        // from GetDailyIncome, which recalculates a stale income.
        private static double? ShareOf(TIFactionState player, int slot)
        {
            return Reads.NumberOrNull(() => ScreenValues.WholePercent(
                player.FractionWeightInSlot(slot, player.OrgProjectAllowed(), player.HabProjectAllowed())));
        }

        // The panel names the leader only once there is a contribution.
        private static TIFactionState LeaderOf(int slot, TechProgress progress)
        {
            TIFactionState leader = GameStateManager.GlobalResearch().Leader(slot);
            if (leader == null || progress.accumulatedResearch <= 0) return null;
            return progress.factionContributions[leader] > 0 ? leader : null;
        }

        private static IEnumerator<object> Projects(TIFactionState player, SnapshotDoc doc)
        {
            ProjectProgress[] started = Reads.List("the player's projects",
                () => player.currentProjectProgress.OrderBy(p => p.slot).ToArray(), doc.Errors);
            foreach (ProjectProgress progress in started)
            {
                AddProject(player, progress, doc);
                yield return null;
            }

            doc.Research.ProjectSlots = Reads.OrNull(() => ProjectSlots(player));
            if (doc.Research.ProjectSlots == null) doc.Errors.Add("the player's project slots could not be read");
            yield return null;

            IEnumerator<object>[] lists =
            {
                DataNames("the list of available projects", () => player.availableProjects.ToArray(),
                    doc.Research.AvailableProjects, doc.Errors),
                DataNames("the list of completed projects", () => player.completedProjectsDistinct.ToArray(),
                    doc.Research.CompletedProjects, doc.Errors),
                VisibleProjects(player, doc),
            };
            foreach (IEnumerator<object> list in lists)
            {
                while (list.MoveNext()) yield return null;
            }
        }

        // The screen gives a closed slot another background and says what opens it
        // (ResearchScreenController.UpdateResearchLists).
        private static List<ProjectSlot> ProjectSlots(TIFactionState player)
        {
            var slots = new List<ProjectSlot>();
            for (int slot = TechSlots; slot < AllSlots; slot++)
            {
                bool open = player.ProjectAllowedInSlot(slot);
                ProjectProgress progress = open ? player.GetProjectProgressInSlot(slot) : null;
                slots.Add(new ProjectSlot
                {
                    SlotNumber = slot - TechSlots + 1,
                    OpenedBy = slot == TechSlots ? "always" : slot == TechSlots + 1 ? "org" : "hab",
                    Open = open,
                    Project = progress == null ? null : progress.projectTemplate.dataName,
                    NeedsPick = open ? (bool?)player.NewProjectRequired(slot) : null,
                });
            }
            return slots;
        }

        private static void AddProject(TIFactionState player, ProjectProgress progress, SnapshotDoc doc)
        {
            // The game moves a project that the player replaces to a slot from AllSlots on, where it keeps
            // its progress (TIFactionState.SetProjectInSlot). One in a closed slot is paused as well
            // (ProjectPaused).
            var record = new Project();
            var read = new RecordReads(record, doc.Errors);
            int slot = read.Required("slot_number", () => progress.slot);
            bool open = read.Required("paused", () => slot < AllSlots && player.ProjectAllowedInSlot(slot));
            if (read.Broken) return;
            record.Completed = read.Required("completed", () => (bool?)progress.completed);
            // A repeatable project is available again, but its points here are those of the finished run.
            if (!open && record.Completed != false) return;
            // Paused ones are shown in the list from which the player picks (SelectableProjects).
            if (!open && !Reads.Holds(() => player.availableProjects.Contains(progress.projectTemplate))) return;
            TIProjectTemplate project = read.Required("template", () => progress.projectTemplate);
            if (project == null) return;
            record.DataName = read.Required("data_name", () => project.dataName);
            record.Name = read.Required("name", () => JsonText.Clean(project.displayName));
            record.Progress = read.Required("progress", () => progress.accumulatedResearch);
            record.Cost = read.Required("cost", () => project.GetResearchCost(player));
            record.Paused = !open;
            if (open)
            {
                record.SlotNumber = slot - TechSlots + 1;
                record.MyWeight = WeightOf(player, slot);
                record.MyShare = ShareOf(player, slot);
            }
            if (!read.Broken) doc.Research.MyProjects.Add(record);
        }

        // For lists that the player sees in full.
        private static IEnumerator<object> DataNames<T>(string description, Func<T[]> list, List<string> into,
            List<string> errors) where T : TIDataTemplate
        {
            bool failed = false;
            foreach (T item in Reads.List(description, list, errors))
            {
                string name = Reads.OrNull(() => item.dataName);
                if (name != null) into.Add(name);
                else failed = true;
                yield return null;
            }
            if (failed) errors.Add(description + " is incomplete: part of it could not be read");
        }

        private static IEnumerator<object> VisibleProjects(TIFactionState player, SnapshotDoc doc)
        {
            TIProjectTemplate[] projects = Reads.List("the list of projects in the tech tree",
                () => TIGlobalResearchState.GetAllProjects().ToArray(), doc.Errors);
            foreach (TIProjectTemplate project in projects)
            {
                // Nothing about a single project may be reported: most of the list is secret.
                string name = Reads.Holds(() => !project.ShouldHide(player)) ? Reads.OrNull(() => project.dataName) : null;
                if (name != null) doc.Research.VisibleProjects.Add(name);
                yield return null;
            }
        }

        private static IEnumerator<object> AlienThreat(TIFactionState player, SnapshotDoc doc)
        {
            var read = new RecordReads(doc.Alien, doc.Errors);
            doc.Alien.ThreatLights = read.Gated("threat_lights",
                () => !player.IsAlienProxy
                    && TIEffectsState.SumEffectsModifiers(Context.DetectAlienActivity, player, 0) >= DetectionToSeeThreat
                    && !TIGlobalValuesState.isSpaceCombatEnabled,
                () => (int?)ThreatLights(player));
            yield return null;

            TIRegionAlienEntityState[] sites = Reads.List("the list of known alien sites",
                () => (TIRegionAlienEntityState[])GameStateManager.AllAlienEntities().Clone(), doc.Errors);
            foreach (TIRegionAlienEntityState site in sites)
            {
                // Virtual: alien activity and xenoforming have their own version.
                if (Reads.Holds(() => site.VisibleToFaction(player))) AddSite(site, doc);
                yield return null;
            }
        }

        private static int ThreatLights(TIFactionState player)
        {
            TIFactionState aliens = GameStateManager.AlienFaction();
            bool warGoal = aliens.FindGoals(GoalType.WarOnFaction, aliens, player, TIFactionState.GoalFilter.none, true)
                .FirstOrDefault() != null;
            return ScreenValues.ThreatLights(player.GetEstimatedAlienHate(),
                TemplateManager.global.alienFactionHateWarValue, warGoal);
        }

        private static void AddSite(TIRegionAlienEntityState site, SnapshotDoc doc)
        {
            var record = new AlienSite();
            var read = new RecordReads(record, doc.Errors);
            record.Kind = read.Required("kind", () => JsonText.Clean(site.displayName));
            record.Region = read.Required("region", () => JsonText.Clean(site.region.displayName));
            if (!read.Broken) doc.Alien.KnownSites.Add(record);
        }
    }
}
