using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // The objectives screen, for objectives that the player has unlocked and not completed. The story
    // text above what must be done is left out.
    internal static partial class Collectors
    {
        private static readonly ObjectiveType[] ListedObjectives =
        {
            ObjectiveType.Campaign, ObjectiveType.General, ObjectiveType.Victory, ObjectiveType.Tutorial,
        };

        private static IEnumerator<object> Objectives(TIFactionState player, SnapshotDoc doc)
        {
            doc.PlayerObjectives = new List<PlayerObjective>();
            foreach (ObjectiveType type in ListedObjectives)
            {
                foreach (TIObjectiveTemplate objective in player.GetObjectivesByTypeAndStatus(type, ObjectiveStatus.Unlocked).ToArray())
                {
                    AddObjective(player, objective, doc);
                    yield return null;
                }
            }
        }

        private static void AddObjective(TIFactionState player, TIObjectiveTemplate objective, SnapshotDoc doc)
        {
            var record = new PlayerObjective();
            var read = new RecordReads(record, doc.Errors);
            record.Name = read.Required("name", () => JsonText.Clean(objective.displayName(player)));
            record.Type = read.Required("type", () => objective.objectiveType.ToString());
            // As the screen decides between its two forms. The form with steps names no techs.
            bool steps = read.Required("text", () => TIObjectiveTemplate.HasChildMilestone(player, objective));
            record.Text = read.Required("text",
                () => steps ? StepsOf(player, objective) : LineOf(objective.solutionUnresolved(player)));
            if (!steps) record.Needs = read.Required("needs", () => NeedsOf(player, objective));
            if (!read.Broken) doc.PlayerObjectives.Add(record);
        }

        // TIObjectiveTemplate.fullParentMilestoneDescription, which tells a done step by its colour.
        private static string StepsOf(TIFactionState player, TIObjectiveTemplate objective)
        {
            var lines = new List<string>();
            foreach (TIObjectiveTemplate step in objective.GetChildMilestones(player, objective))
            {
                bool done = player.milestones.Contains(player.GetMileStoneFromObjective(step));
                lines.Add((lines.Count + 1).ToString(CultureInfo.InvariantCulture) + ") "
                    + LineOf(step.solutionUnresolved(player)) + (done ? " (done)" : ""));
            }
            return string.Join(" ", lines);
        }

        private static string LineOf(string text)
        {
            return ScreenValues.OneLine(JsonText.Clean(text));
        }

        // The red lines of TIObjectiveTemplate.NeededTechsAndProjects. That returns them as one text
        // without template names, and tells what is done only by colour.
        private static List<Needed> NeedsOf(TIFactionState player, TIObjectiveTemplate objective)
        {
            var needs = new List<Needed>();
            TIHabModuleTemplate module = objective.targetHabModuleTemplate;
            TIGenericTechTemplate target = objective.targetProjectTemplate;
            if (target == null) target = objective.targetTechTemplate;
            if (target == null && module != null) target = module.RequiredProject;
            if (target == null || target.TechPrereqs.Count == 0) return needs;

            if (module != null && !IsDone(player, module.RequiredProject)) needs.Add(NeededOf(module.RequiredProject));
            for (int i = 0; i < target.TechPrereqs.Count; i++)
            {
                TIGenericTechTemplate tech = target.TechPrereqs[i];
                TIGenericTechTemplate other = i == 0 ? target.AltTechPrereq0 : i == 1 ? target.AltTechPrereq1 : null;
                if (other != null && !other.IsEverAvailableToFaction(player)) other = null;
                if (other != null && !tech.IsEverAvailableToFaction(player))
                {
                    tech = other;
                    other = null;
                }
                if (IsDone(player, tech) || (other != null && IsDone(player, other))) continue;
                Needed needed = NeededOf(tech);
                if (other != null) needed.Or = other.dataName;
                needs.Add(needed);
            }
            return needs;
        }

        private static bool IsDone(TIFactionState player, TIGenericTechTemplate tech)
        {
            var project = tech as TIProjectTemplate;
            if (project != null) return player.completedProjects.Contains(project);
            var global = tech as TITechTemplate;
            return global != null && TIGlobalResearchState.FinishedTechs().Contains(global);
        }

        private static Needed NeededOf(TIGenericTechTemplate tech)
        {
            return new Needed
            {
                Kind = tech is TIProjectTemplate ? "project" : "tech",
                DataName = tech.dataName,
                Name = JsonText.Clean(tech.displayName),
            };
        }
    }
}
