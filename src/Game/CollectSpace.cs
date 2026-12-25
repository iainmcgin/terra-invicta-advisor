using System;
using System.Collections.Generic;
using System.Globalization;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        private static IEnumerator<object> Habs(TIFactionState player, SnapshotDoc doc)
        {
            TIHabState[] habs = Reads.List("the list of known habs", () => player.KnownHabs.ToArray(), doc.Errors);
            foreach (TIHabState hab in habs)
            {
                if (Reads.Holds(() => hab.VisibleToFaction(player))) AddHab(hab, doc);
                yield return null;
            }
        }

        private static void AddHab(TIHabState hab, SnapshotDoc doc)
        {
            var record = new Hab();
            var read = new RecordReads(record, doc.Errors);
            record.Id = read.Required("id", () => (int)hab.ID);
            record.Name = read.Required("name", () => JsonText.Clean(hab.displayName));
            record.Faction = read.Optional("faction", () => RefTo(hab.faction));
            record.Type = read.Required("type", () => hab.habType.ToString());
            record.Tier = read.Required("tier", () => hab.tier);
            record.Location = read.Required("location", () => JsonText.Clean(hab.LocationName));
            record.Modules = read.Optional("modules", () => Names(hab.AllModules(), m => m.moduleTemplate.displayName));
            record.UnderConstruction = read.Optional("under_construction", () => UnderConstruction(hab));
            if (!read.Broken) doc.Habs.Add(record);
        }

        // As the icon and the tooltip of a module on the screens. Neither asks for more intel than the hab does,
        // but the tooltip has no date for a module of the aliens, and another one for a module that is being
        // decommissioned (TIHabModuleState.FullSummary).
        private static List<Construction> UnderConstruction(TIHabState hab)
        {
            var building = new List<Construction>();
            foreach (TIHabModuleState module in hab.AllModules())
            {
                if (!module.underConstruction) continue;
                building.Add(new Construction
                {
                    Module = JsonText.Clean(module.moduleTemplate.displayName),
                    Completion = module.IsAlien() || module.decommissioning ? null : module.completionDate.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture),
                });
            }
            return building;
        }

        private static IEnumerator<object> Fleets(TIFactionState player, SnapshotDoc doc)
        {
            if (!PrivateState.KnowsFleetNames) doc.Errors.Add("Fleet names cannot be read in this version of the game");
            TISpaceFleetState[] fleets = Reads.List("the list of known fleets", () => player.KnownFleets.ToArray(), doc.Errors);
            foreach (TISpaceFleetState fleet in fleets)
            {
                if (Reads.Holds(() => fleet.VisibleToFaction(player) && fleet.ships.Count > 0)) AddFleet(player, fleet, doc);
                yield return null;
            }
        }

        private static void AddFleet(TIFactionState player, TISpaceFleetState fleet, SnapshotDoc doc)
        {
            var record = new Fleet();
            var read = new RecordReads(record, doc.Errors);
            record.Id = read.Required("id", () => (int)fleet.ID);
            record.Name = read.Gated("name", () => PrivateState.HasFleetName(fleet, player), () => NameFor(player, fleet)) ?? Unknown;
            record.Faction = read.Optional("faction", () => RefTo(fleet.faction));
            record.Location = read.Optional("location", () => LocationOf(player, fleet, read));
            // The screens do not say that a transfer is planned, so this hides the field for every
            // fleet that fails the condition, with or without one.
            record.Destination = read.Gated("destination", () => ShowsTransfer(player, fleet),
                () => DestinationOf(player, fleet, read));
            // The end of the last leg, as in FleetTransferTwoLiner, which the screens show under this gate.
            record.Arrival = read.Gated("arrival", () => ShowsTransfer(player, fleet),
                () => fleet.trajectory == null ? null : Written(fleet.trajectory.finalArrivalTime));
            record.ShipCount = read.Optional("ship_count", () => (int?)fleet.ships.Count);
            record.ShipClasses = read.Optional("ship_classes", () => Names(fleet.ships, s => s.template.fullClassName));
            record.DeltaVKps = read.Optional("delta_v_kps", () => (double?)fleet.currentDeltaV_kps);
            if (!read.Broken) doc.Fleets.Add(record);
        }

        private static string LocationOf(TIFactionState player, TISpaceFleetState fleet, RecordReads read)
        {
            TIGameState dock = fleet.dockedLocation;
            if (dock != null) return NameOrHide(player, dock, "location", read);
            TIOrbitState orbit = fleet.orbitState;
            return orbit == null ? null : JsonText.Clean(orbit.displayName);
        }

        private static bool ShowsTransfer(TIFactionState player, TISpaceFleetState fleet)
        {
            TIFactionState owner = fleet.faction;
            return owner == player || (owner != null && owner.permanentAlly(player))
                || (fleet.transferAssigned && fleet.trajectory.launched);
        }

        private static string DestinationOf(TIFactionState player, TISpaceFleetState fleet, RecordReads read)
        {
            Trajectory path = fleet.trajectory;
            if (path == null) return null;
            // The first leg only, like the screens' text: SpaceObjectDetailController.FleetTransferTwoLiner
            // checks for an exit first, then uses TISpaceFleetState.GetLocationDescription, which
            // has the order and the Valid checks below.
            if (path.exitsSolarSystem) return "Leaving the solar system";
            if (TIGameState.Valid(path.destinationFleet)) return NameOrHide(player, path.destinationFleet, "destination", read);
            if (TIGameState.Valid(path.destinationStation)) return NameOrHide(player, path.destinationStation, "destination", read);
            if (path.collisionTarget != null) return JsonText.Clean(path.collisionTarget.displayName);
            if (path.destinationOrbit != null) return JsonText.Clean(path.destinationOrbit.displayName);
            read.Hide("destination"); // A null alone would say that there is no transfer.
            return null;
        }

        private static string NameOrHide(TIFactionState player, TIGameState place, string field, RecordReads read)
        {
            string name = NameFor(player, place);
            if (name == null) read.Hide(field);
            return name;
        }
    }
}
