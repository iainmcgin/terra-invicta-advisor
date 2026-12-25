using System.Collections.Generic;
using System.Globalization;
using Newtonsoft.Json;
using Newtonsoft.Json.Converters;
using Newtonsoft.Json.Serialization;

// The documents of contract/snapshot.schema.json and contract/odds.schema.json. The schemas say
// what each field means, and what a null means.
//
// Fields that the contract does not require are left out when they have no value (NullValueHandling.Ignore).
// They are optional so that the server can also read a file from a mod that does not know them.
//
// Required.Always marks what the contract does not allow to be null. DocumentRepair leaves out a
// record with a null there, so one bad record does not block the file.
//
// ToString names a record in `errors`. It uses only what the record itself exports, and has to
// work when parts of it are missing.
namespace TerraInvictaAdvisor.Core
{
    public sealed class SnapshotDoc
    {
        [JsonProperty("format_version")]
        public int FormatVersion { get; set; } = 1;

        [JsonProperty("mod_version", Required = Required.Always)]
        public string ModVersion { get; set; }

        [JsonProperty("game_version", Required = Required.Always)]
        public string GameVersion { get; set; }

        [JsonProperty("session", Required = Required.Always)]
        public string Session { get; set; }

        [JsonProperty("session_start_date", NullValueHandling = NullValueHandling.Ignore)]
        public string SessionStartDate { get; set; }

        [JsonProperty("campaign_id", NullValueHandling = NullValueHandling.Ignore)]
        public string CampaignId { get; set; }

        [JsonProperty("pass_start_date", Required = Required.Always)]
        public string PassStartDate { get; set; }

        [JsonProperty("game_date", Required = Required.Always)]
        public string GameDate { get; set; }

        [JsonProperty("player_faction", Required = Required.Always)]
        public Ref PlayerFaction { get; set; }

        [JsonProperty("mission_phase_active")]
        public bool MissionPhaseActive { get; set; }

        [JsonProperty("notes", Required = Required.Always)]
        public List<string> Notes { get; set; } = new List<string>();

        [JsonProperty("errors", Required = Required.Always)]
        public List<string> Errors { get; set; } = new List<string>();

        [JsonProperty("factions", Required = Required.Always)]
        public List<Faction> Factions { get; set; } = new List<Faction>();

        [JsonProperty("nations", Required = Required.Always)]
        public List<Nation> Nations { get; set; } = new List<Nation>();

        [JsonProperty("councilors", Required = Required.Always)]
        public List<Councilor> Councilors { get; set; } = new List<Councilor>();

        [JsonProperty("habs", Required = Required.Always)]
        public List<Hab> Habs { get; set; } = new List<Hab>();

        [JsonProperty("fleets", Required = Required.Always)]
        public List<Fleet> Fleets { get; set; } = new List<Fleet>();

        // Null until they are read: an empty list would say that there are none.
        [JsonProperty("space_bodies", NullValueHandling = NullValueHandling.Ignore)]
        public List<SpaceBody> SpaceBodies { get; set; }

        [JsonProperty("orgs", NullValueHandling = NullValueHandling.Ignore)]
        public List<Org> Orgs { get; set; }

        // Null: could not be read.
        [JsonProperty("other_orgs", NullValueHandling = NullValueHandling.Ignore)]
        public List<OtherOrg> OtherOrgs { get; set; }

        [JsonProperty("research", Required = Required.Always)]
        public Research Research { get; set; } = new Research();

        [JsonProperty("alien", Required = Required.Always)]
        public Alien Alien { get; set; } = new Alien();

        // Null: could not be read.
        [JsonProperty("mission_log", NullValueHandling = NullValueHandling.Ignore)]
        public List<MissionReport> MissionLog { get; set; }

        // Null: could not be read.
        [JsonProperty("events", NullValueHandling = NullValueHandling.Ignore)]
        public List<ToldEvent> Events { get; set; }

        // Null: could not be read.
        [JsonProperty("federations", NullValueHandling = NullValueHandling.Ignore)]
        public List<Federation> Federations { get; set; }

        // Null: could not be read.
        [JsonProperty("player_objectives", NullValueHandling = NullValueHandling.Ignore)]
        public List<PlayerObjective> PlayerObjectives { get; set; }
    }

    public sealed class Ref
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        public override string ToString()
        {
            return Label.Of("", Id, Name);
        }
    }

    public sealed class Faction
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("is_player")]
        public bool IsPlayer { get; set; }

        [JsonProperty("is_alien")]
        public bool IsAlien { get; set; }

        [JsonProperty("resources")]
        public Dictionary<string, double> Resources { get; set; }

        [JsonProperty("monthly_income")]
        public Dictionary<string, double> MonthlyIncome { get; set; }

        [JsonProperty("mission_control_used")]
        public double? MissionControlUsed { get; set; }

        [JsonProperty("mission_control_capacity")]
        public double? MissionControlCapacity { get; set; }

        [JsonProperty("control_point_capacity")]
        public double? ControlPointCapacity { get; set; }

        [JsonProperty("control_point_use")]
        public double? ControlPointUse { get; set; }

        [JsonProperty("current_projects")]
        public List<string> CurrentProjects { get; set; }

        [JsonProperty("completed_projects")]
        public List<string> CompletedProjects { get; set; }

        [JsonProperty("objectives")]
        public List<string> Objectives { get; set; }

        [JsonProperty("treaties", NullValueHandling = NullValueHandling.Ignore)]
        public List<string> Treaties { get; set; }

        [JsonProperty("pool_orgs", NullValueHandling = NullValueHandling.Ignore)]
        public List<string> PoolOrgs { get; set; }

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return Label.Of("faction", Id, Name);
        }
    }

    public sealed class Nation
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("gdp")]
        public double Gdp { get; set; }

        [JsonProperty("per_capita_gdp")]
        public double PerCapitaGdp { get; set; }

        [JsonProperty("population")]
        public double Population { get; set; }

        [JsonProperty("democracy")]
        public double Democracy { get; set; }

        [JsonProperty("education")]
        public double Education { get; set; }

        [JsonProperty("inequality")]
        public double Inequality { get; set; }

        [JsonProperty("cohesion")]
        public double Cohesion { get; set; }

        [JsonProperty("unrest")]
        public double Unrest { get; set; }

        [JsonProperty("unrest_rest_value", NullValueHandling = NullValueHandling.Ignore)]
        public double? UnrestRestValue { get; set; }

        [JsonProperty("unrest_change_month", NullValueHandling = NullValueHandling.Ignore)]
        public double? UnrestChangeMonth { get; set; }

        [JsonProperty("sustainability")]
        public double Sustainability { get; set; }

        [JsonProperty("military_tech")]
        public double? MilitaryTech { get; set; }

        [JsonProperty("control_point_cost")]
        public double? ControlPointCost { get; set; }

        [JsonProperty("nuclear_weapons")]
        public int NuclearWeapons { get; set; }

        [JsonProperty("armies")]
        public int Armies { get; set; }

        [JsonProperty("research_month")]
        public double? ResearchMonth { get; set; }

        [JsonProperty("investment_points_month", NullValueHandling = NullValueHandling.Ignore)]
        public double? InvestmentPointsMonth { get; set; }

        [JsonProperty("direct_investment_limit", NullValueHandling = NullValueHandling.Ignore)]
        public int? DirectInvestmentLimit { get; set; }

        [JsonProperty("direct_investment_left", NullValueHandling = NullValueHandling.Ignore)]
        public int? DirectInvestmentLeft { get; set; }

        [JsonProperty("direct_investment", NullValueHandling = NullValueHandling.Ignore)]
        public List<InvestmentPrice> DirectInvestment { get; set; }

        // Null: in none.
        [JsonProperty("federation", NullValueHandling = NullValueHandling.Ignore)]
        public Ref Federation { get; set; }

        [JsonProperty("can_leave_federation", NullValueHandling = NullValueHandling.Ignore)]
        public bool? CanLeaveFederation { get; set; }

        [JsonProperty("leave_federation_blocked_by", NullValueHandling = NullValueHandling.Ignore)]
        public List<string> LeaveFederationBlockedBy { get; set; }

        [JsonProperty("boost_month")]
        public double BoostMonth { get; set; }

        [JsonProperty("funding_month")]
        public double FundingMonth { get; set; }

        // Null: in no federation.
        [JsonProperty("boost_month_shared", NullValueHandling = NullValueHandling.Ignore)]
        public double? BoostMonthShared { get; set; }

        [JsonProperty("funding_month_shared", NullValueHandling = NullValueHandling.Ignore)]
        public double? FundingMonthShared { get; set; }

        [JsonProperty("funding_limit_month", NullValueHandling = NullValueHandling.Ignore)]
        public double? FundingLimitMonth { get; set; }

        [JsonProperty("space_program", NullValueHandling = NullValueHandling.Ignore)]
        public bool? SpaceProgram { get; set; }

        // Null: the screen does not show it without a space program.
        [JsonProperty("boost_per_completion", NullValueHandling = NullValueHandling.Ignore)]
        public double? BoostPerCompletion { get; set; }

        [JsonProperty("boost_per_completion_low", NullValueHandling = NullValueHandling.Ignore)]
        public double? BoostPerCompletionLow { get; set; }

        [JsonProperty("priority_progress", NullValueHandling = NullValueHandling.Ignore)]
        public Dictionary<string, double> PriorityProgress { get; set; }

        [JsonProperty("regions", NullValueHandling = NullValueHandling.Ignore)]
        public List<string> Regions { get; set; }

        [JsonProperty("navies", NullValueHandling = NullValueHandling.Ignore)]
        public int? Navies { get; set; }

        [JsonProperty("navies_max", NullValueHandling = NullValueHandling.Ignore)]
        public int? NaviesMax { get; set; }

        [JsonProperty("mission_control")]
        public int MissionControl { get; set; }

        [JsonProperty("executive_faction")]
        public Ref ExecutiveFaction { get; set; }

        [JsonProperty("control_points", Required = Required.Always)]
        public List<ControlPoint> ControlPoints { get; set; } = new List<ControlPoint>();

        [JsonProperty("public_opinion", Required = Required.Always)]
        public Dictionary<string, double> PublicOpinion { get; set; } = new Dictionary<string, double>();

        [JsonProperty("wars", Required = Required.Always)]
        public List<Ref> Wars { get; set; } = new List<Ref>();

        [JsonProperty("allies", Required = Required.Always)]
        public List<Ref> Allies { get; set; } = new List<Ref>();

        [JsonProperty("rivals", Required = Required.Always)]
        public List<Ref> Rivals { get; set; } = new List<Ref>();

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return Label.Of("nation", Id, Name);
        }
    }

    public sealed class Federation
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("leader", Required = Required.Always)]
        public Ref Leader { get; set; }

        [JsonProperty("members", Required = Required.Always)]
        public List<Ref> Members { get; set; } = new List<Ref>();

        [JsonProperty("leader_can_veto")]
        public bool LeaderCanVeto { get; set; }

        public override string ToString()
        {
            return Label.Of("federation", Id, Name);
        }
    }

    public sealed class PlayerObjective
    {
        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("type", Required = Required.Always)]
        public string Type { get; set; }

        [JsonProperty("text", Required = Required.Always)]
        public string Text { get; set; }

        [JsonProperty("needs", Required = Required.Always)]
        public List<Needed> Needs { get; set; } = new List<Needed>();

        [JsonProperty("count", NullValueHandling = NullValueHandling.Ignore)]
        public double? Count { get; set; }

        [JsonProperty("progress", NullValueHandling = NullValueHandling.Ignore)]
        public double? Progress { get; set; }

        public override string ToString()
        {
            return Label.Of("objective", null, Name);
        }
    }

    public sealed class Needed
    {
        // "tech" or "project".
        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        [JsonProperty("data_name", Required = Required.Always)]
        public string DataName { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        // The dataName of a tech or project that does as well.
        [JsonProperty("or", NullValueHandling = NullValueHandling.Ignore)]
        public string Or { get; set; }

        public override string ToString()
        {
            return Label.Of(Kind ?? "something needed", DataName, Name);
        }
    }

    // What one investment point costs the player when bought for a priority.
    public sealed class InvestmentPrice
    {
        [JsonProperty("priority", Required = Required.Always)]
        public string Priority { get; set; }

        [JsonProperty("cost", Required = Required.Always)]
        public Dictionary<string, double> Cost { get; set; } = new Dictionary<string, double>();

        [JsonProperty("can_buy")]
        public int CanBuy { get; set; }

        public override string ToString()
        {
            return Label.Of("price of", null, Priority);
        }
    }

    public sealed class ControlPoint
    {
        [JsonProperty("faction")]
        public Ref Faction { get; set; }

        [JsonProperty("type", Required = Required.Always)]
        public string Type { get; set; }

        [JsonProperty("executive")]
        public bool Executive { get; set; }

        [JsonProperty("defended")]
        public bool Defended { get; set; }

        [JsonProperty("benefits_disabled")]
        public bool BenefitsDisabled { get; set; }

        [JsonProperty("disabled_until", NullValueHandling = NullValueHandling.Ignore)]
        public string DisabledUntil { get; set; }

        [JsonProperty("defended_until", NullValueHandling = NullValueHandling.Ignore)]
        public string DefendedUntil { get; set; }

        [JsonProperty("priorities", NullValueHandling = NullValueHandling.Ignore)]
        public Dictionary<string, double> Priorities { get; set; }

        public override string ToString()
        {
            return Label.Of("control point", Type, null);
        }
    }

    public sealed class Councilor
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("is_mine")]
        public bool IsMine { get; set; }

        [JsonProperty("faction")]
        public Ref Faction { get; set; }

        [JsonProperty("job")]
        public string Job { get; set; }

        [JsonProperty("location")]
        public string Location { get; set; }

        [JsonProperty("attributes")]
        public Dictionary<string, double> Attributes { get; set; }

        [JsonProperty("traits")]
        public List<string> Traits { get; set; }

        [JsonProperty("orgs")]
        public List<string> Orgs { get; set; }

        [JsonProperty("missions")]
        public List<string> Missions { get; set; }

        [JsonProperty("current_mission")]
        public string CurrentMission { get; set; }

        [JsonProperty("mission_target")]
        public string MissionTarget { get; set; }

        [JsonProperty("xp", NullValueHandling = NullValueHandling.Ignore)]
        public int? Xp { get; set; }

        [JsonProperty("augmentations", NullValueHandling = NullValueHandling.Ignore)]
        public List<Augmentation> Augmentations { get; set; }

        [JsonProperty("turned")]
        public bool? Turned { get; set; }

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            // UnidentifiedCouncilors gives the number later.
            return Id == 0 ? "an unidentified councilor" : Label.Of("councilor", Id, Name);
        }
    }

    public sealed class Augmentation
    {
        [JsonProperty("attribute")]
        public string Attribute { get; set; }

        [JsonProperty("gains")]
        public string Gains { get; set; }

        [JsonProperty("loses")]
        public string Loses { get; set; }

        [JsonProperty("xp")]
        public int Xp { get; set; }

        [JsonProperty("cost", Required = Required.Always)]
        public Dictionary<string, double> Cost { get; set; } = new Dictionary<string, double>();

        [JsonProperty("affordable")]
        public bool Affordable { get; set; }

        public override string ToString()
        {
            return "augmentation " + (Attribute ?? Gains ?? Loses ?? "without a name");
        }
    }

    public sealed class Hab
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("faction")]
        public Ref Faction { get; set; }

        [JsonProperty("type", Required = Required.Always)]
        public string Type { get; set; }

        [JsonProperty("tier")]
        public int Tier { get; set; }

        [JsonProperty("location", Required = Required.Always)]
        public string Location { get; set; }

        [JsonProperty("modules")]
        public List<string> Modules { get; set; }

        [JsonProperty("under_construction", NullValueHandling = NullValueHandling.Ignore)]
        public List<Construction> UnderConstruction { get; set; }

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return Label.Of("hab", Id, Name);
        }
    }

    // A module that is being built.
    public sealed class Construction
    {
        [JsonProperty("module", Required = Required.Always)]
        public string Module { get; set; }

        [JsonProperty("completion")]
        public string Completion { get; set; }

        public override string ToString()
        {
            return Label.Of("module under construction", null, Module);
        }
    }

    public sealed class Fleet
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("faction")]
        public Ref Faction { get; set; }

        [JsonProperty("location")]
        public string Location { get; set; }

        [JsonProperty("destination")]
        public string Destination { get; set; }

        [JsonProperty("ship_count")]
        public int? ShipCount { get; set; }

        [JsonProperty("ship_classes")]
        public List<string> ShipClasses { get; set; }

        [JsonProperty("delta_v_kps")]
        public double? DeltaVKps { get; set; }

        [JsonProperty("arrival", NullValueHandling = NullValueHandling.Ignore)]
        public string Arrival { get; set; }

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return Label.Of("fleet", Id, Name);
        }
    }

    public sealed class SpaceBody
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("orbits")]
        public string Orbits { get; set; }

        [JsonProperty("survey", Required = Required.Always)]
        public string Survey { get; set; }

        [JsonProperty("survey_due")]
        public string SurveyDue { get; set; }

        [JsonProperty("can_send_probe")]
        public bool? CanSendProbe { get; set; }

        [JsonProperty("launches")]
        public List<Launch> Launches { get; set; }

        [JsonProperty("mine_boost")]
        public double? MineBoost { get; set; }

        [JsonProperty("sites", Required = Required.Always)]
        public List<HabSite> Sites { get; set; } = new List<HabSite>();

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return Label.Of("space body", Id, Name);
        }
    }

    public sealed class Launch
    {
        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        [JsonProperty("to")]
        public string To { get; set; }

        [JsonProperty("cost", Required = Required.Always)]
        public Dictionary<string, double> Cost { get; set; } = new Dictionary<string, double>();

        [JsonProperty("days")]
        public double? Days { get; set; }

        public override string ToString()
        {
            return "launch of " + (Kind ?? "something");
        }
    }

    // The core of a tier 1 base, sent from Earth.
    public sealed class OutpostPrice
    {
        [JsonProperty("cost", Required = Required.Always)]
        public Dictionary<string, double> Cost { get; set; } = new Dictionary<string, double>();

        [JsonProperty("days", NullValueHandling = NullValueHandling.Ignore)]
        public double? Days { get; set; }

        public override string ToString()
        {
            return "price of an outpost";
        }
    }

    public sealed class HabSite
    {
        [JsonProperty("site", Required = Required.Always)]
        public string Site { get; set; }

        [JsonProperty("irradiated")]
        public bool? Irradiated { get; set; }

        [JsonProperty("monthly_output")]
        public Dictionary<string, double> MonthlyOutput { get; set; }

        [JsonProperty("lowest_output")]
        public Dictionary<string, double> LowestOutput { get; set; }

        [JsonProperty("highest_output")]
        public Dictionary<string, double> HighestOutput { get; set; }

        [JsonProperty("base")]
        public Ref Base { get; set; }

        [JsonProperty("base_owner")]
        public Ref BaseOwner { get; set; }

        [JsonProperty("free", NullValueHandling = NullValueHandling.Ignore)]
        public bool? Free { get; set; }

        // Null: it is not free, or the player cannot send one.
        [JsonProperty("outpost", NullValueHandling = NullValueHandling.Ignore)]
        public OutpostPrice Outpost { get; set; }

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return "site " + (Site ?? "without a name");
        }
    }

    // Of another faction.
    public sealed class OtherOrg
    {
        [JsonProperty("faction", Required = Required.Always)]
        public Ref Faction { get; set; }

        [JsonProperty("seen_in", Required = Required.Always)]
        public string SeenIn { get; set; }

        [JsonProperty("org", Required = Required.Always)]
        public Org Org { get; set; }

        public override string ToString()
        {
            return Org == null ? "org of another faction" : Org.ToString();
        }
    }

    // Also in screen.dat.
    public sealed class Org
    {
        [JsonProperty("id")]
        public int Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("tier")]
        public int Tier { get; set; }

        [JsonProperty("place", Required = Required.Always)]
        public string Place { get; set; }

        [JsonProperty("councilor")]
        public Ref Councilor { get; set; }

        [JsonProperty("active")]
        public bool? Active { get; set; }

        [JsonProperty("cost")]
        public Dictionary<string, double> Cost { get; set; }

        [JsonProperty("monthly_income")]
        public Dictionary<string, double> MonthlyIncome { get; set; }

        [JsonProperty("attributes")]
        public Dictionary<string, double> Attributes { get; set; }

        [JsonProperty("priority_bonuses")]
        public Dictionary<string, double> PriorityBonuses { get; set; }

        [JsonProperty("research_bonuses")]
        public Dictionary<string, double> ResearchBonuses { get; set; }

        [JsonProperty("mining_bonus")]
        public double? MiningBonus { get; set; }

        [JsonProperty("missions")]
        public List<string> Missions { get; set; }

        [JsonProperty("project")]
        public string Project { get; set; }

        [JsonProperty("requires_traits")]
        public List<string> RequiresTraits { get; set; }

        [JsonProperty("prohibits_traits")]
        public List<string> ProhibitsTraits { get; set; }

        [JsonProperty("requires_nation")]
        public string RequiresNation { get; set; }

        [JsonProperty("can_take")]
        public List<Ref> CanTake { get; set; }

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return Label.Of("org", Id, Name);
        }
    }

    public sealed class Research
    {
        [JsonProperty("techs", Required = Required.Always)]
        public List<Tech> Techs { get; set; } = new List<Tech>();

        [JsonProperty("finished_techs", Required = Required.Always)]
        public List<string> FinishedTechs { get; set; } = new List<string>();

        [JsonProperty("my_projects", Required = Required.Always)]
        public List<Project> MyProjects { get; set; } = new List<Project>();

        // Null: could not be read.
        [JsonProperty("project_slots", NullValueHandling = NullValueHandling.Ignore)]
        public List<ProjectSlot> ProjectSlots { get; set; }

        [JsonProperty("available_projects", Required = Required.Always)]
        public List<string> AvailableProjects { get; set; } = new List<string>();

        [JsonProperty("completed_projects", Required = Required.Always)]
        public List<string> CompletedProjects { get; set; } = new List<string>();

        [JsonProperty("visible_projects", Required = Required.Always)]
        public List<string> VisibleProjects { get; set; } = new List<string>();

        public override string ToString()
        {
            return "research";
        }
    }

    public sealed class Tech
    {
        [JsonProperty("data_name", Required = Required.Always)]
        public string DataName { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("progress")]
        public double Progress { get; set; }

        [JsonProperty("cost")]
        public double Cost { get; set; }

        [JsonProperty("leader")]
        public Ref Leader { get; set; }

        // Null: could not be read.
        [JsonProperty("contributions", NullValueHandling = NullValueHandling.Ignore)]
        public Dictionary<string, double> Contributions { get; set; }

        // How the player shares out research. Null: could not be read.
        [JsonProperty("my_weight", NullValueHandling = NullValueHandling.Ignore)]
        public double? MyWeight { get; set; }

        [JsonProperty("my_share", NullValueHandling = NullValueHandling.Ignore)]
        public double? MyShare { get; set; }

        public override string ToString()
        {
            return Label.Of("tech", DataName, Name);
        }
    }

    public sealed class Project
    {
        [JsonProperty("data_name", Required = Required.Always)]
        public string DataName { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("progress")]
        public double Progress { get; set; }

        [JsonProperty("cost")]
        public double Cost { get; set; }

        // How the player shares out research. Null: could not be read.
        [JsonProperty("my_weight", NullValueHandling = NullValueHandling.Ignore)]
        public double? MyWeight { get; set; }

        [JsonProperty("my_share", NullValueHandling = NullValueHandling.Ignore)]
        public double? MyShare { get; set; }

        // From 1. Null: paused.
        [JsonProperty("slot_number", NullValueHandling = NullValueHandling.Ignore)]
        public int? SlotNumber { get; set; }

        [JsonProperty("paused", NullValueHandling = NullValueHandling.Ignore)]
        public bool? Paused { get; set; }

        // Null: could not be read.
        [JsonProperty("completed", NullValueHandling = NullValueHandling.Ignore)]
        public bool? Completed { get; set; }

        public override string ToString()
        {
            return Label.Of("project", DataName, Name);
        }
    }

    public sealed class ProjectSlot
    {
        [JsonProperty("slot_number")]
        public int SlotNumber { get; set; }

        // "always", "org" or "hab".
        [JsonProperty("opened_by", Required = Required.Always)]
        public string OpenedBy { get; set; }

        [JsonProperty("open")]
        public bool Open { get; set; }

        // Null: empty or closed.
        [JsonProperty("project", NullValueHandling = NullValueHandling.Ignore)]
        public string Project { get; set; }

        // Null: closed.
        [JsonProperty("needs_pick", NullValueHandling = NullValueHandling.Ignore)]
        public bool? NeedsPick { get; set; }

        public override string ToString()
        {
            return "project slot";
        }
    }

    public sealed class Alien
    {
        [JsonProperty("threat_lights")]
        public int? ThreatLights { get; set; }

        [JsonProperty("known_sites", Required = Required.Always)]
        public List<AlienSite> KnownSites { get; set; } = new List<AlienSite>();

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return "alien";
        }
    }

    public sealed class AlienSite
    {
        [JsonProperty("region", Required = Required.Always)]
        public string Region { get; set; }

        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        public override string ToString()
        {
            return Label.Of("alien site", Kind, Region);
        }
    }

    public sealed class ToldEvent
    {
        [JsonProperty("date", Required = Required.Always)]
        public string Date { get; set; }

        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        [JsonProperty("text", Required = Required.Always)]
        public string Text { get; set; }

        [JsonProperty("report", NullValueHandling = NullValueHandling.Ignore)]
        public string Report { get; set; }

        public override string ToString()
        {
            return "event";
        }
    }

    public sealed class MissionReport
    {
        [JsonProperty("date", Required = Required.Always)]
        public string Date { get; set; }

        [JsonProperty("text", Required = Required.Always)]
        public string Text { get; set; }

        [JsonProperty("outcome", NullValueHandling = NullValueHandling.Ignore)]
        public string Outcome { get; set; }

        [JsonProperty("report", NullValueHandling = NullValueHandling.Ignore)]
        public string Report { get; set; }

        public override string ToString()
        {
            return "mission log entry";
        }
    }

    public sealed class OddsDoc
    {
        [JsonProperty("format_version")]
        public int FormatVersion { get; set; } = 1;

        [JsonProperty("session", Required = Required.Always)]
        public string Session { get; set; }

        [JsonProperty("game_date", Required = Required.Always)]
        public string GameDate { get; set; }

        [JsonProperty("complete")]
        public bool Complete { get; set; }

        [JsonProperty("evaluations")]
        public int Evaluations { get; set; }

        [JsonProperty("cap")]
        public int Cap { get; set; }

        [JsonProperty("entries", Required = Required.Always)]
        public List<Entry> Entries { get; set; } = new List<Entry>();

        [JsonProperty("not_computed", Required = Required.Always)]
        public List<NotComputed> NotComputed { get; set; } = new List<NotComputed>();

        [JsonProperty("skipped_missions", Required = Required.Always)]
        public List<SkippedMission> SkippedMissions { get; set; } = new List<SkippedMission>();

        [JsonProperty("errors", Required = Required.Always)]
        public List<string> Errors { get; set; } = new List<string>();
    }

    public sealed class Entry
    {
        [JsonProperty("councilor", Required = Required.Always)]
        public Ref Councilor { get; set; }

        [JsonProperty("mission", Required = Required.Always)]
        public string Mission { get; set; }

        [JsonProperty("mission_name", Required = Required.Always)]
        public string MissionName { get; set; }

        [JsonProperty("target", Required = Required.Always)]
        public Ref Target { get; set; }

        [JsonProperty("certain")]
        public bool Certain { get; set; }

        [JsonProperty("resource")]
        public string Resource { get; set; }

        [JsonProperty("chances", Required = Required.Always)]
        public List<Chance> Chances { get; set; } = new List<Chance>();

        public override string ToString()
        {
            return Label.Of("mission", Mission, MissionName)
                + (Councilor == null ? "" : " by councilor " + Councilor) + (Target == null ? "" : " on target " + Target);
        }
    }

    public sealed class Chance
    {
        [JsonProperty("spend")]
        public double Spend { get; set; }

        // C# does not allow a member to have its type's name.
        [JsonProperty("chance")]
        public double Value { get; set; }

        // Left out when false, which keeps the file short.
        [JsonProperty("worked_out", DefaultValueHandling = DefaultValueHandling.Ignore)]
        public bool WorkedOut { get; set; }

        // The player cannot pay this spend.
        [JsonProperty("above_stock", DefaultValueHandling = DefaultValueHandling.Ignore)]
        public bool AboveStock { get; set; }

        public override string ToString()
        {
            return "spend " + Spend.ToString(CultureInfo.InvariantCulture);
        }
    }

    public sealed class NotComputed
    {
        [JsonProperty("councilor", Required = Required.Always)]
        public Ref Councilor { get; set; }

        [JsonProperty("mission", Required = Required.Always)]
        public string Mission { get; set; }

        [JsonProperty("mission_name", Required = Required.Always)]
        public string MissionName { get; set; }

        [JsonConverter(typeof(StringEnumConverter), typeof(CamelCaseNamingStrategy))]
        [JsonProperty("spend_level")]
        public SpendLevel SpendLevel { get; set; }

        [JsonProperty("targets_missing")]
        public int TargetsMissing { get; set; }

        public override string ToString()
        {
            return Label.Of("mission", Mission, MissionName)
                + (Councilor == null ? "" : " by councilor " + Councilor) + ", spend level " + SpendLevel;
        }
    }

    // A mission that is never evaluated. It does not make the sweep incomplete.
    public sealed class SkippedMission
    {
        [JsonProperty("councilor", Required = Required.Always)]
        public Ref Councilor { get; set; }

        [JsonProperty("mission", Required = Required.Always)]
        public string Mission { get; set; }

        [JsonProperty("mission_name", Required = Required.Always)]
        public string MissionName { get; set; }

        public override string ToString()
        {
            return Label.Of("mission", Mission, MissionName) + (Councilor == null ? "" : " by councilor " + Councilor);
        }
    }

    internal static class Label
    {
        // "nation 5 (Japan)", without the parts that are missing.
        public static string Of(string kind, object id, string name)
        {
            string label = kind;
            if (id != null) label += (label == "" ? "" : " ") + id;
            if (name != null) label += " (" + name + ")";
            return label;
        }
    }
}
