using System;
using System.Collections.Generic;
using System.Globalization;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // Fills a snapshot with what the player's faction can see. docs/visibility.md gives the member
    // and the condition for every field. Do not swap in a member that looks the same.
    //
    // The game runs between two steps of an iterator. So each step checks again that its object
    // exists and is visible, and builds a whole record: no record mixes two moments.
    internal static partial class Collectors
    {
        private const string Unknown = UnidentifiedCouncilors.Name;

        public static IEnumerator<object> Snapshot(TIFactionState player, SnapshotDoc doc, StepTimes times)
        {
            doc.PassStartDate = Today();
            doc.PlayerFaction = RefTo(player);
            doc.CampaignId = CurrentCampaignId();
            doc.Notes.Add("Councilors, habs, fleets and alien sites that the player has not detected are never listed, so there can be more.");
            yield return null;

            IEnumerator<object>[] sections =
            {
                times.Watch("factions", Factions(player, doc)),
                times.Watch("nations", Nations(player, doc)),
                times.Watch("federations", Whole(Federations(doc), "federations", () => doc.Federations = null, doc.Errors)),
                times.Watch("councilors", Councilors(player, doc)),
                times.Watch("habs", Habs(player, doc)),
                times.Watch("fleets", Fleets(player, doc)),
                times.Watch("space bodies", Whole(SpaceBodies(player, doc), "space bodies", () => doc.SpaceBodies = null, doc.Errors)),
                times.Watch("orgs", Whole(Orgs(player, doc), "orgs", () => doc.Orgs = null, doc.Errors)),
                times.Watch("orgs of other factions", Whole(OtherOrgs(player, doc), "orgs of other factions", () => DropOtherOrgs(doc), doc.Errors)),
                times.Watch("techs", Techs(player, doc)),
                times.Watch("projects", Projects(player, doc)),
                times.Watch("alien threat", AlienThreat(player, doc)),
                times.Watch("mission log", MissionLog(player, doc)),
                times.Watch("events", Events(player, doc)),
                times.Watch("objectives", Whole(Objectives(player, doc), "objectives", () => doc.PlayerObjectives = null, doc.Errors)),
            };
            foreach (IEnumerator<object> section in sections)
            {
                while (section.MoveNext()) yield return null;
            }

            doc.MissionPhaseActive = TIMissionPhaseState.InMissionPhase();
            doc.GameDate = Today();
        }

        // Runs a section that may be missing from the file. If it throws, `drop` takes out what it has
        // collected, because half a list would say that the rest does not exist.
        private static IEnumerator<object> Whole(IEnumerator<object> section, string name, Action drop, List<string> errors)
        {
            while (Reads.Moves(section, name, drop, errors, Main.LogFailure)) yield return null;
        }

        private static void DropOtherOrgs(SnapshotDoc doc)
        {
            doc.OtherOrgs = null;
            foreach (Faction faction in doc.Factions)
            {
                faction.PoolOrgs = null;
                if (!faction.IsPlayer) new RecordReads(faction, doc.Errors).Hide("pool_orgs");
            }
        }

        // Null when the save has nothing to make it from.
        public static string CurrentCampaignId()
        {
            return Reads.OrNull(() => CampaignId.Of(GameStateManager.GlobalValues().realWorldCampaignStart.ExportTime()));
        }

        private static string Today()
        {
            return Written(TITimeState.Now());
        }

        private static string Written(TIDateTime date)
        {
            return date.ExportTime().ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
        }

        // For an optional field without an `unknown` of its own: null when it cannot be read.
        private static string DateOf(Func<TIDateTime> read)
        {
            return Reads.OrNull(() => Written(read()));
        }

        private static Ref RefTo(TIFactionState faction)
        {
            return faction == null ? null : new Ref { Id = (int)faction.ID, Name = FactionName(faction) };
        }

        internal static string FactionName(TIFactionState faction)
        {
            return JsonText.Clean(faction.displayNameCapitalized);
        }

        // Null for a fleet that the player has no name for. GetDisplayName would then make one up
        // and store it in the save.
        private static string NameFor(TIFactionState player, TIGameState state)
        {
            return IsUnnamedFleet(player, state) ? null : JsonText.Clean(state.GetDisplayName(player));
        }

        private static bool IsUnnamedFleet(TIFactionState player, TIGameState state)
        {
            var fleet = state as TISpaceFleetState;
            return fleet != null && !PrivateState.HasFleetName(fleet, player);
        }

        private static List<string> Names<T>(IEnumerable<T> items, Func<T, string> name)
        {
            var names = new List<string>();
            foreach (T item in items) names.Add(JsonText.Clean(name(item)));
            return names;
        }
    }
}
