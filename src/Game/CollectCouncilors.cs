using System;
using System.Collections.Generic;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // Loyalty is not here: the view returns apparent loyalty for it without saying so.
        private static readonly CouncilorAttribute[] Attributes =
        {
            CouncilorAttribute.Persuasion, CouncilorAttribute.Investigation, CouncilorAttribute.Espionage,
            CouncilorAttribute.Command, CouncilorAttribute.Administration, CouncilorAttribute.Science,
            CouncilorAttribute.Security, CouncilorAttribute.ApparentLoyalty,
        };

        private static IEnumerator<object> Councilors(TIFactionState player, SnapshotDoc doc)
        {
            // Not every TICouncilorState: that would include candidates for recruitment.
            TICouncilorState[] councilors = Reads.List("the list of known councilors", AllCouncilors, doc.Errors);
            var unidentified = new UnidentifiedCouncilors();
            foreach (TICouncilorState councilor in councilors)
            {
                if (Reads.Holds(() => InSnapshot(player, councilor))) AddCouncilor(player, councilor, doc, unidentified);
                yield return null;
            }
            unidentified.WriteTo(doc);
        }

        private static TICouncilorState[] AllCouncilors()
        {
            var councilors = new List<TICouncilorState>();
            foreach (TIFactionState faction in GameStateManager.AllFactions()) councilors.AddRange(faction.councilors);
            return councilors.ToArray();
        }

        private static bool InSnapshot(TIFactionState player, TICouncilorState councilor)
        {
            if (councilor.deleted || !(councilor.active || councilor.detained)) return false;
            return councilor.faction == player
                || (player.HasIntelOnCouncilorLocation(councilor) && player.GetViewofCouncilor(councilor).location != null);
        }

        private static void AddCouncilor(TIFactionState player, TICouncilorState councilor, SnapshotDoc doc,
            UnidentifiedCouncilors unidentified)
        {
            bool own = Reads.Holds(() => councilor.faction == player);
            // Asked once, so that no record has the real ID without the name, or the name without the ID.
            bool identified = Reads.Holds(() => player.HasIntelOnCouncilorBasicData(councilor));
            Func<bool> basicData = () => identified;
            Func<bool> details = () => identified && player.HasIntelOnCouncilorDetails(councilor);
            // Other factions' missions stay hidden while they are being assigned.
            Func<bool> mission = () => player.HasIntelOnCouncilorMission(councilor)
                && (own || !TIMissionPhaseState.InMissionPhase());

            var record = new Councilor { IsMine = own };
            bool showId = own || identified;
            List<string> errors = showId ? doc.Errors : new List<string>();
            var read = new RecordReads(record, errors);
            if (showId) record.Id = read.Required("id", () => (int)councilor.ID);
            CouncilorView view = read.Required("the view of it", () => player.GetViewofCouncilor(councilor));
            // The reason is in `errors`. Of another faction's councilor InSnapshot has just read the same view.
            if (read.Broken) return;
            record.Name = read.Gated("name", basicData, () => JsonText.Clean(view.displayNameCurrent)) ?? Unknown;
            record.Faction = read.Gated("faction", basicData, () => RefTo(view.factionCurrent));
            record.Job = read.Gated("job", basicData, () => JsonText.Clean(view.councilorJobStringCurrent));
            record.Location = read.Gated("location", () => own || player.HasIntelOnCouncilorLocation(councilor),
                () => LocationOf(player, view, own, read));

            if (Reads.Holds(details))
            {
                record.Attributes = AttributesOf(player, councilor, view, own, read);
            }
            else
            {
                read.Hide("attributes");
            }

            record.Traits = read.Gated("traits", basicData, () => Names(view.traits, t => t.displayName));
            // Without details the view returns only the traits that are easy to see.
            if (!Reads.Holds(details)) read.Hide("traits");

            record.Orgs = read.Gated("orgs", details, () => Names(view.orgs, o => o.displayName));
            record.Missions = read.Gated("missions", details, () => Names(view.GetMissionsList(councilor), m => m.displayName));

            record.Xp = read.Gated("xp", () => own, () => (int?)councilor.XP);
            record.Augmentations = read.Gated("augmentations", () => own, () => AugmentationsOf(councilor));

            // The view has a text for "no mission", so ask first.
            record.CurrentMission = read.Gated("current_mission", mission,
                () => view.HasMission ? JsonText.Clean(view.currentMissionDisplayName) : null);
            record.MissionTarget = read.Gated("mission_target", mission, () => MissionTargetOf(player, view, read));

            // False from the view can also mean that the player cannot tell, even for an own councilor.
            record.Turned = read.Gated("turned", () => view.turned || player.HasIntelOnCouncilorSecrets(councilor),
                () => (bool?)view.turned);

            if (!showId) unidentified.Add(record, errors);
            else if (!read.Broken) doc.Councilors.Add(record);
        }

        // From the view: during the mission phase it gives another faction's councilor its old place.
        private static string LocationOf(TIFactionState player, CouncilorView view, bool own, RecordReads read)
        {
            TIGameState place = view.location;
            if (!TIGameState.Valid(place))
            {
                if (!own) read.Hide("location");
                return null;
            }
            if (IsUnnamedFleet(player, place))
            {
                read.Hide("location");
                return null;
            }
            return JsonText.Clean(view.locationString(false));
        }

        private static string MissionTargetOf(TIFactionState player, CouncilorView view, RecordReads read)
        {
            TIGameState target = view.currentMissionTarget;
            if (target == null) return null;
            // For such a councilor the view's text is "Unknown".
            var councilor = target as TICouncilorState;
            if (IsUnnamedFleet(player, target)
                || (councilor != null && !player.HasMemoryOnCouncilorBasicData(councilor)))
            {
                read.Hide("mission_target");
                return null;
            }
            return JsonText.Clean(view.currentMissionTargetDisplayName);
        }

        private static Dictionary<string, double> AttributesOf(TIFactionState player, TICouncilorState councilor,
            CouncilorView view, bool own, RecordReads read)
        {
            var values = new Dictionary<string, double>();
            foreach (CouncilorAttribute attribute in Attributes)
            {
                AddAttribute(values, councilor, attribute, () => true, view, read);
            }
            AddAttribute(values, councilor, CouncilorAttribute.Loyalty,
                () => player.HasIntelOnCouncilorSecrets(councilor) || (own && councilor.transparentLoyalty), view, read);
            return values;
        }

        private static void AddAttribute(Dictionary<string, double> values, TICouncilorState councilor,
            CouncilorAttribute attribute, Func<bool> visible, CouncilorView view, RecordReads read)
        {
            string key = attribute.ToString();
            double? value = read.Gated("attributes." + key, visible, () => (double?)view.GetAttribute(attribute));
            if (value.HasValue) values.Add(key, value.Value);
        }
    }
}
