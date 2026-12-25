using System;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // What OddsSource shares with the collectors, above all their rule for fleets without a name.
    internal static partial class Collectors
    {
        internal static string CurrentDate()
        {
            return Today();
        }

        // Null for a councilor that the player cannot identify: TemporaryRefs then gives a number that is
        // not the ID. Never councilor.displayName, which is the real name even then.
        internal static Ref CouncilorRef(TIFactionState player, TICouncilorState councilor)
        {
            if (councilor.faction != player && !player.HasIntelOnCouncilorBasicData(councilor)) return null;
            string name = player.GetViewofCouncilor(councilor).displayNameCurrent;
            return new Ref { Id = (int)councilor.ID, Name = JsonText.Clean(name) };
        }

        // The place in FillOutTargetDropdown, for a councilor that CouncilorRef does not name. The view
        // gives it only with intel on the location, and during the mission phase gives the old place.
        internal static string PlaceOf(TIFactionState player, TICouncilorState councilor)
        {
            CouncilorView view = player.GetViewofCouncilor(councilor);
            TIGameState place = view.location;
            if (!TIGameState.Valid(place) || IsUnnamedFleet(player, FleetOf(place) ?? place)) return null;
            return JsonText.Clean(view.locationString(true));
        }

        // For any other target.
        internal static Ref TargetRef(TIFactionState player, TIGameState target)
        {
            if (target is TICouncilorState) throw new ArgumentException("A councilor needs CouncilorRef.");
            return new Ref { Id = (int)target.ID, Name = JsonText.Clean(TargetName(player, target)) };
        }

        // The text of CouncilorMissionCanvasController.FillOutTargetDropdown, without its icons and chance.
        private static string TargetName(TIFactionState player, TIGameState target)
        {
            TISpaceFleetState fleet = FleetOf(target);
            // Without the names, HasFleetName fails and the fleet counts as unnamed.
            if (fleet != null && !Reads.Holds(() => PrivateState.HasFleetName(fleet, player))) return Unknown;

            if (target.isRegionState || target.isRegionAlienEntity || target.isRegionSpaceFacility)
            {
                return target.GetDisplayName(player) + Loc.T("UI.MissionPhase.TargetSeries", target.ref_nation.displayName);
            }
            if (fleet != null || target.isHabState) return TIUtilities.GetLocationString(target, true, false);
            return target.GetDisplayName(player);
        }

        // Of a ship too, because the text for a ship includes the name of its fleet.
        private static TISpaceFleetState FleetOf(TIGameState state)
        {
            var ship = state as TISpaceShipState;
            return ship == null ? state as TISpaceFleetState : ship.fleet;
        }
    }
}
