using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // The space bodies tab of the Intel screen, which lists every body to every player, and the
    // sites as BaseSiteListItemController shows them. What a site holds is exact only after the
    // player's own survey.
    internal static partial class Collectors
    {
        private static readonly FactionResource[] MinedResources =
        {
            FactionResource.Water, FactionResource.Volatiles, FactionResource.Metals,
            FactionResource.NobleMetals, FactionResource.Fissiles,
        };

        private static IEnumerator<object> SpaceBodies(TIFactionState player, SnapshotDoc doc)
        {
            doc.SpaceBodies = new List<SpaceBody>();
            foreach (TISpaceBodyState body in new List<TISpaceBodyState>(GameStateManager.AllSpaceBodies()))
            {
                if (body.objectType != SpaceObjectType.Star) AddSpaceBody(player, body, doc);
                yield return null;
            }
        }

        private static void AddSpaceBody(TIFactionState player, TISpaceBodyState body, SnapshotDoc doc)
        {
            var record = new SpaceBody();
            var read = new RecordReads(record, doc.Errors);
            record.Id = read.Required("id", () => (int)body.ID);
            record.Name = read.Required("name", () => JsonText.Clean(body.displayName));
            record.Orbits = read.Optional("orbits",
                () => body.barycenter == null ? null : JsonText.Clean(body.barycenter.displayName));
            record.Survey = read.Required("survey", () => SurveyOf(player, body));
            if (record.Survey == "probe_on_its_way")
            {
                record.SurveyDue = read.Optional("survey_due", () =>
                {
                    TIDateTime due = player.ProspectorArrival(body);
                    if ((object)due != null) return Written(due);
                    read.Hide("survey_due");
                    return null;
                });
            }
            else if (record.Survey == "fleet_surveying")
            {
                read.Hide("survey_due");
            }
            record.CanSendProbe = read.Optional("can_send_probe", () => (bool?)player.CanProspectWithProbe(body, false));
            List<PlaceCost> outposts = Reads.OrNull(() => OutpostCosts(player, body));
            record.Launches = read.Optional("launches", () => LaunchesTo(player, body, outposts));
            record.MineBoost = read.Optional("mine_boost", () => MineBoost(player, body));
            if (read.Broken) return;
            // Such as a gas giant that the player cannot reach: its record would be empty.
            if (body.habSites.Length == 0 && record.Launches != null && record.Launches.Count == 0) return;

            bool surveyed = record.Survey == "done";
            foreach (TIHabSiteState site in body.habSites) AddSite(player, site, surveyed, outposts, record, doc.Errors);
            doc.SpaceBodies.Add(record);
        }

        private static string SurveyOf(TIFactionState player, TISpaceBodyState body)
        {
            if (player.Prospected(body)) return "done";
            if (player.FleetSurveyingPlanet(body)) return "fleet_surveying";
            return player.ProspectorEnRoute(body) ? "probe_on_its_way" : "none";
        }

        private static void AddSite(TIFactionState player, TIHabSiteState site, bool surveyed,
            List<PlaceCost> outposts, SpaceBody body, List<string> errors)
        {
            var record = new HabSite();
            var read = new RecordReads(record, errors);
            record.Site = read.Required("site", () => JsonText.Clean(site.displayName));
            record.Irradiated = read.Optional("irradiated", () => (bool?)site.irradiated);
            if (surveyed)
            {
                // The Prospecting tab of the Intel screen lists every site of a surveyed body, and its filter
                // "No Faction Presence" tests just this, whatever the player knows of the base
                // (IntelScreenController.UpdateHabSitesListVisibility).
                record.Free = read.Optional("free", () => (bool?)(site.hab == null));
                record.MonthlyOutput = read.Optional("monthly_output", () => OutputOf(site));
            }
            else
            {
                read.Hide("free");
                record.LowestOutput = read.Optional("lowest_output", () => PossibleOutputOf(site, 0));
                record.HighestOutput = read.Optional("highest_output", () => PossibleOutputOf(site, 1));
            }
            if (HasKnownBase(player, site))
            {
                record.Base = read.Optional("base",
                    () => new Ref { Id = (int)site.hab.ID, Name = JsonText.Clean(site.hab.displayName) });
                record.BaseOwner = read.Optional("base_owner", () => RefTo(site.hab.faction));
            }
            else if (outposts == null)
            {
                read.Hide("outpost");
            }
            else
            {
                PlaceCost here = outposts.FirstOrDefault(item => item.Place == site);
                if (here != null) record.Outpost = read.Optional("outpost", () => OutpostPriceAt(player, here.Cost));
            }
            if (!read.Broken) body.Sites.Add(record);
        }

        private static Dictionary<string, double> OutputOf(TIHabSiteState site)
        {
            var output = new Dictionary<string, double>();
            foreach (FactionResource resource in MinedResources)
            {
                double amount = ScreenValues.Stock(site.GetMonthlyProduction(resource), true);
                if (amount != 0) output[resource.ToString()] = amount;
            }
            return output;
        }

        private static Dictionary<string, double> PossibleOutputOf(TIHabSiteState site, int end)
        {
            var output = new Dictionary<string, double>();
            foreach (FactionResource resource in MinedResources)
            {
                double amount = ScreenValues.SiteOutput(
                    site.GetHabSiteMinProductivity_month(resource), site.GetHabSiteMaxProductivity_month(resource))[end];
                if (amount != 0) output[resource.ToString()] = amount;
            }
            return output;
        }
    }
}
