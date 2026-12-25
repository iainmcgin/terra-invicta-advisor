using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

// Writes what the mod would write, for the server's test `csharp_output_loads` to read.
// `just check-join` runs both. A value changed here has to be changed there too.
public class EmitSample
{
    // Quotes, a backslash, letters outside ASCII, one outside the first Unicode plane, and a
    // character that JSON allows but JavaScript does not.
    private const string AwkwardName = "Zoë \"Ace\" O\\Brien, Łódź 王小明 🚀\u2028end";

    private static readonly string Folder = Path.Combine(Repository.Root, "build", "emitted");

    private static Ref Player => new() { Id = 4001, Name = "The Resistance" };

    [Fact]
    public void Documents_are_written_for_the_server_to_load()
    {
        // First, so that a failure cannot leave the server's test an older file.
        if (Directory.Exists(Folder)) Directory.Delete(Folder, recursive: true);

        Emit(Folder, Full(), FullOdds(), FullScreen(), FullLog());
        // One document cannot hold an empty and a filled list in the same place at its top level.
        Emit(Path.Combine(Folder, "empty"), Empty(), EmptyOdds(), EmptyScreen(), EmptyLog());
    }

    // Through the writer's queue and thread, as in the game.
    private static void Emit(string folder, SnapshotDoc snapshot, OddsDoc odds, ScreenDoc screen, LogDoc log)
    {
        using var writer = new SnapshotWriter(folder);
        writer.Enqueue("snapshot.dat", snapshot, snapshot.Errors);
        writer.Enqueue("odds.dat", odds, odds.Errors);
        writer.Enqueue("screen.dat", screen, screen.Errors);
        writer.Enqueue("log.dat", log, log.Errors);

        var written = SpinWait.SpinUntil(
            () => new[] { "snapshot.dat", "odds.dat", "screen.dat", "log.dat" }.All(name => File.Exists(Path.Combine(folder, name))),
            TimeSpan.FromSeconds(10));
        Assert.True(written, $"The writer did not write every file: {writer.LastError}");
        Assert.True(snapshot.Errors.Count == ErrorsPutIn(snapshot), "The writer had to repair the snapshot: " + string.Join("; ", snapshot.Errors));
        Assert.True(odds.Errors.Count == 0, "The writer had to repair the odds: " + string.Join("; ", odds.Errors));
        Assert.True(screen.Errors.Count == 0, "The writer had to repair the screen: " + string.Join("; ", screen.Errors));
        Assert.True(log.Errors.Count == 0, "The writer had to repair the log: " + string.Join("; ", log.Errors));
    }

    private static int ErrorsPutIn(SnapshotDoc snapshot) => snapshot.Factions.Count == 0 ? 0 : 1;

    // Every nullable field is null in one record and has a value in another, except the alien
    // record's, of which there is only one: that is null in Empty.
    private static SnapshotDoc Full() => new()
    {
        ModVersion = "0.1.0",
        GameVersion = "1.0.65",
        CampaignId = "00c0ffee00c0ffee",
        SessionStartDate = "2027-02-27",
        Session = "session-1",
        PassStartDate = "2027-02-28",
        GameDate = "2027-03-01",
        PlayerFaction = Player,
        MissionPhaseActive = true,
        Notes = { "There may be others.\nSecond line\twith a tab." },
        Errors = { "some faction incomes or mission control totals were not ready" },
        Factions =
        {
            new Faction
            {
                Id = 4001, Name = "The Resistance", IsPlayer = true,
                Resources = new() { ["Money"] = -1234.5, ["Boost"] = 7, ["Exotics"] = 0, ["Influence"] = 0.1 },
                MonthlyIncome = new() { ["Money"] = -0.000001, ["Research"] = 1e21 },
                MissionControlUsed = 14, MissionControlCapacity = 20.5,
                ControlPointCapacity = 202, ControlPointUse = 204.5,
                CurrentProjects = [], CompletedProjects = ["Project_A"], Objectives = ["Objective \"One\""],
            },
            new Faction
            {
                Id = 4002, Name = "Humanity First", Treaties = ["NAP", "Intel"], PoolOrgs = ["Pool Org"],
                Unknown =
                {
                    "resources", "monthly_income", "mission_control_used", "mission_control_capacity",
                    "control_point_capacity", "control_point_use",
                    "current_projects", "completed_projects", "objectives",
                },
            },
        },
        Nations =
        {
            new Nation
            {
                // Numbers at the ends of what a double and an int can hold.
                Id = int.MaxValue, Name = "Côte d'Ivoire", Gdp = double.MaxValue, PerCapitaGdp = double.Epsilon,
                Population = 9007199254740993, Democracy = 8, Education = 10.25, Inequality = -0.0, Cohesion = 1.0 / 3,
                Unrest = 1e-7, Sustainability = -3.5, MilitaryTech = 5, ControlPointCost = 6.25, NuclearWeapons = 0, Armies = 2,
                ResearchMonth = 310, InvestmentPointsMonth = 41.25, UnrestRestValue = 10, UnrestChangeMonth = -0.5,
                DirectInvestmentLimit = 95, DirectInvestmentLeft = 83, DirectInvestment = [new InvestmentPrice { Priority = "Economy", Cost = { ["Money"] = 64.4, ["Operations"] = 0.05 }, CanBuy = 83 }],
                BoostMonth = -2.5, FundingMonth = -45, BoostMonthShared = 0.125, FundingMonthShared = 1.0 / 3, FundingLimitMonth = 1e-7, SpaceProgram = false,
                BoostPerCompletion = 0.03333, BoostPerCompletionLow = 0.01, PriorityProgress = new() { ["Mission Control"] = 24.99 }, Regions = ["Sakha", "2026_Tehran"], Navies = 0, NaviesMax = 6,
                Federation = new Ref { Id = 11001, Name = "Union africaine" }, CanLeaveFederation = false, LeaveFederationBlockedBy = ["Côte d'Ivoire leads."], MissionControl = -3, ExecutiveFaction = Player,
                ControlPoints =
                {
                    new ControlPoint { Faction = Player, Type = "MassMedia", Executive = true, Defended = true, BenefitsDisabled = true, DisabledUntil = "2027-04-14", DefendedUntil = "2028-02-29", Priorities = new() { ["Mission Control"] = 3, ["Boost"] = 1 } },
                    new ControlPoint { Type = "Aristocracy" },
                },
                PublicOpinion = { ["The Resistance"] = 0.31, ["Undecided"] = 0.69 },
                Wars = { new Ref { Id = 5002, Name = "Türkiye" } },
                Allies = { new Ref { Id = 5003, Name = "Japan" } },
                Rivals = { new Ref { Id = 5004, Name = "China" } },
            },
            new Nation { Id = 5002, Name = "Türkiye", Unknown = { "research_month", "investment_points_month", "control_point_cost", "unrest_rest_value", "unrest_change_month", "direct_investment_limit", "direct_investment_left", "direct_investment" } },
        },
        Federations =
        [
            new Federation
            {
                Id = 11001, Name = "Union africaine", Leader = new Ref { Id = int.MaxValue, Name = "Côte d'Ivoire" },
                Members = [new Ref { Id = int.MaxValue, Name = "Côte d'Ivoire" }, new Ref { Id = 5003, Name = "Japan" }], LeaderCanVeto = true,
            },
        ],
        PlayerObjectives =
        [
            new PlayerObjective { Name = "Objective \"One\"", Type = "Secondary", Text = "Do it.", Count = 5, Progress = 0.5 },
            new PlayerObjective { Name = "Two", Type = "Primary", Text = "Finish it.", Needs = [new Needed { Kind = "project", DataName = "Project_B", Name = "Project B" }] },
        ],
        Councilors =
        {
            new Councilor
            {
                Id = 6001, Name = AwkwardName, IsMine = true, Faction = Player, Job = "Spy", Location = "Łódź",
                Attributes = new() { ["Persuasion"] = 25, ["Loyalty"] = -1 }, Traits = ["Loyal"], Orgs = [], Missions = ["Advise"],
                CurrentMission = "Advise", MissionTarget = "Côte d'Ivoire", Turned = false, Xp = 0,
                Augmentations =
                [
                    new Augmentation { Attribute = "Command", Xp = 20 },
                    new Augmentation { Gains = "Résistant", Loses = "Loyal", Xp = 10, Cost = new() { ["Money"] = 0.5 }, Affordable = true },
                ],
            },
            new Councilor
            {
                Id = -1, Name = "Unknown",
                Unknown =
                {
                    "name", "faction", "job", "location", "attributes", "traits", "orgs", "missions", "current_mission",
                    "mission_target", "turned", "xp", "augmentations",
                },
            },
        },
        Habs =
        {
            new Hab { Id = 7001, Name = "Alpha \\ Base", Faction = Player, Type = "Base", Tier = 3, Location = "Mars", Modules = ["Core", "Core"],
                UnderConstruction = [new Construction { Module = "Core", Completion = "2027-04-02" }, new Construction { Module = "Core" }] },
            new Hab { Id = 7002, Name = "Derelict", Type = "Station", Tier = 1, Location = "Low Earth Orbit", Unknown = { "modules", "under_construction" } },
        },
        Fleets =
        {
            new Fleet
            {
                Id = 8001, Name = "First 🚀", Faction = Player, Location = "Alpha", Destination = "Mars",
                ShipCount = 2, ShipClasses = ["Gunship", "Gunship"], DeltaVKps = 12, Arrival = "2027-12-31",
            },
            new Fleet { Id = 8002, Name = "Unknown", Unknown = { "name", "faction", "destination", "arrival", "ship_count", "ship_classes", "delta_v_kps" } },
        },
        SpaceBodies =
        [
            new SpaceBody
            {
                Id = 10001, Name = "Luna", Orbits = "Earth", Survey = "probe_on_its_way", SurveyDue = "2027-03-01", CanSendProbe = true, MineBoost = 18.42,
                Launches =
                [
                    new Launch { Kind = "probe", Cost = new() { ["Boost"] = 1.1, ["Money"] = 7.5 } },
                    new Launch { Kind = "outpost", To = "Crater", Cost = new() { ["Boost"] = 5.1 }, Days = 34.5 },
                ],
                Sites =
                [
                    new HabSite
                    {
                        Site = "Crater", Irradiated = true, MonthlyOutput = null, LowestOutput = new() { ["Metals"] = 1 }, HighestOutput = new() { ["Metals"] = 2.5 },
                        Base = null, BaseOwner = null, Outpost = new OutpostPrice { Cost = new() { ["Boost"] = 6.6, ["Money"] = 15.4 }, Days = 34.5 }, Unknown = { "monthly_output", "free" },
                    },
                ],
            },
            new SpaceBody
            {
                Id = 10002, Name = "Ceres", Survey = "done",
                Sites =
                [
                    new HabSite
                    {
                        Site = "Occator", Unknown = { "irradiated" }, MonthlyOutput = new() { ["Water"] = 1.5 },
                        Base = new Ref { Id = 7001, Name = "Base" }, BaseOwner = new Ref { Id = 4001, Name = "Us" }, Free = false,
                    },
                ],
                Unknown = { "orbits", "can_send_probe", "launches" },
            },
        ],
        Orgs =
        [
            new Org
            {
                Id = 9001, Name = "Łódź Group", Tier = 3, Place = "market", Cost = new() { ["Money"] = 120, ["Influence"] = 1.5 },
                MonthlyIncome = new() { ["Money"] = 12.5 }, Attributes = new() { ["Persuasion"] = 2, ["Security"] = -1 },
                PriorityBonuses = new() { ["Economy"] = 0.05 }, ResearchBonuses = new() { ["Energy"] = 0.1 }, MiningBonus = 0.02,
                Missions = ["Purge"], Project = "Project B", RequiresTraits = ["Loyal"], ProhibitsTraits = [], RequiresNation = "Japan",
                CanTake = [new Ref { Id = 6001, Name = AwkwardName }],
            },
            new Org
            {
                Id = 9002, Name = "Held Org", Tier = 1, Place = "councilor", Councilor = new Ref { Id = 6001, Name = AwkwardName }, Active = false,
                Unknown =
                {
                    "monthly_income", "attributes", "priority_bonuses", "research_bonuses", "mining_bonus", "missions", "project", "requires_traits",
                    "prohibits_traits", "requires_nation",
                },
            },
        ],
        OtherOrgs =
        [
            new OtherOrg
            {
                Faction = new Ref { Id = 4002, Name = "Humanity First" }, SeenIn = "takeover_targets",
                Org = new Org { Id = 9003, Name = "Pool Org", Tier = 1, Place = "pool", MonthlyIncome = new() { ["Money"] = 12.5 }, Attributes = new() { ["Command"] = 2 }, PriorityBonuses = new() { ["Economy"] = 0.05 }, ResearchBonuses = new() { ["Energy"] = 0.1 }, MiningBonus = 0.02, Missions = ["Purge"], Project = "Project B", RequiresTraits = ["Loyal"], ProhibitsTraits = ["Pacifist"], RequiresNation = "Japan", },
            },
        ],
        Research = new Research
        {
            Techs =
            {
                new Tech { DataName = "TechA", Name = "Tech A", Progress = 10, Cost = 2500, Leader = Player, Contributions = new() { ["The Resistance"] = 10, ["Humanity First"] = 0 }, MyWeight = 3, MyShare = 0.75 },
                new Tech { DataName = "TechB", Name = "Tech B", Progress = 0, Cost = 12345678.9 },
            },
            FinishedTechs = { "TechC" },
            MyProjects =
            {
                new Project { DataName = "Project_B", Name = "Project B", Progress = 0.5, Cost = 100, MyWeight = 1, MyShare = 0.25, SlotNumber = 1, Paused = false, Completed = false },
                new Project { DataName = "Project_C", Name = "Project C", Progress = 333.6, Cost = 500, Paused = true },
            },
            ProjectSlots = new()
            {
                new ProjectSlot { SlotNumber = 1, OpenedBy = "always", Open = true, Project = "Project_B", NeedsPick = false },
                new ProjectSlot { SlotNumber = 2, OpenedBy = "org", Open = true, NeedsPick = true },
                new ProjectSlot { SlotNumber = 3, OpenedBy = "hab", Open = false },
            },
            AvailableProjects = { "Project_B" },
            CompletedProjects = { "Project_A" },
            VisibleProjects = { "Project_A", "Project_B", "Project_C" },
        },
        Alien = new Alien { ThreatLights = 5, KnownSites = { new AlienSite { Region = "Sibérie", Kind = "Landing" } } },
        MissionLog = new()
        {
            new MissionReport { Date = "2027-03-01", Text = "Ann rolled a Success.", Outcome = "Success", Report = "It worked." },
            new MissionReport { Date = "2027-02-15", Text = "Someone failed." },
        },
        Events = new()
        {
            new ToldEvent { Date = "2027-02-27", Kind = "crackdown", Text = "Our adversaries did it.", Report = "It is vulnerable." },
            new ToldEvent { Date = "2027-02-15", Kind = "coup", Text = "A coup." },
        },
    };

    private static OddsDoc FullOdds()
    {
        var councilor = new Ref { Id = 6001, Name = AwkwardName };
        NotComputed Missing(SpendLevel level, int targets) => new()
        {
            Councilor = councilor, Mission = "Purge", MissionName = "Purge", SpendLevel = level, TargetsMissing = targets,
        };
        return new OddsDoc
        {
            Session = "session-1",
            GameDate = "2027-03-01",
            Complete = false,
            Evaluations = 2,
            Cap = 20000,
            Entries =
            {
                new Entry
                {
                    Councilor = councilor, Mission = "GainInfluence", MissionName = "Control Nation",
                    Target = new Ref { Id = 5002, Name = "Türkiye" }, Resource = "Influence",
                    Chances = { new Chance { Spend = 0, Value = 0.07 }, new Chance { Spend = 512, Value = 0.99, WorkedOut = true }, new Chance { Spend = 1024, Value = 1 }, new Chance { Spend = 2048, Value = 1, WorkedOut = true, AboveStock = true } },
                },
                new Entry
                {
                    Councilor = councilor, Mission = "Advise", MissionName = "Advise",
                    Target = new Ref { Id = 5003, Name = "Japan" }, Certain = true, Chances = { new Chance { Spend = 0, Value = 1 } },
                },
            },
            NotComputed = { Missing(SpendLevel.Zero, 1), Missing(SpendLevel.Max, 2), Missing(SpendLevel.Half, 3), Missing(SpendLevel.Quarter, 4) },
            SkippedMissions = { new SkippedMission { Councilor = councilor, Mission = "SkippedOne", MissionName = "Skipped \"One\"" } },
        };
    }

    private static SnapshotDoc Empty() => new()
    {
        ModVersion = "0.1.0",
        GameVersion = "1.0.65",
        Session = "session-2",
        PassStartDate = "2026-01-01",
        GameDate = "2026-01-01",
        PlayerFaction = Player,
        Alien = new Alien { Unknown = { "threat_lights" } },
    };

    // Null in every field that is null in no other place here.
    private static ScreenDoc EmptyScreen() => new()
    {
        Session = "session-2",
        GameDate = "2026-01-01",
        Trade = new Trade { Deal = new Deal { Faction = new Ref { Id = 4002, Name = "Humanity First" } } },
    };

    private static ScreenDoc FullScreen() => new()
    {
        Session = "session-1",
        GameDate = "2027-03-01",
        Paused = false,
        Speed = "Fast",
        WaitingForAnswer = true,
        Screen = "council",
        Tab = "orgs",
        OwnPanel = new Shown { Kind = "councilor", Id = 6001, Name = AwkwardName },
        DetailPanel = new Shown { Kind = "region", Id = 21, Name = "Abidjan", Nation = new Ref { Id = int.MaxValue, Name = "Côte d'Ivoire" } },
        Chosen = { new Shown { Kind = "project", Name = "Project B", DataName = "Project_B" } },
        Dialogs = { new Dialog { Kind = "message", Title = "Council \"A\"" }, new Dialog { Kind = "codex" } },
        Choice = new Choice
        {
            Text = "Zoë asks: \"What now?\"",
            Options = { new ChoiceOption { Label = "Pay.", Detail = "Costs: 10 Operations", Available = true }, new ChoiceOption { Label = "Wait." } },
        },
        Trade = new Trade { Deal = new Deal { Faction = new Ref { Id = 4002, Name = "Humanity First" }, Give = { new DealItem { Kind = "resource", Name = "Influence", Amount = 5 } }, Get = { new DealItem { Kind = "org", Name = "Org \"B\"", Id = 9 } }, Treaty = "NAP", ExchangeIntel = true, ImprovesRelations = true }, Offers = new TradeOffers
            {
                Mine = new TradeSide { Unknown = { "resources", "limits" } },
                Theirs = new TradeSide
                {
                    Resources = new() { ["Money"] = 120 }, Limits = new() { ["Money"] = 48 }, Orgs = { new OfferedOrg { CanAdd = true, Org = new Org { Id = 9004, Name = "Offered Org", Tier = 1, Place = "councilor", Active = true, MonthlyIncome = new() { ["Money"] = 12.5 }, Attributes = new() { ["Command"] = 2 }, PriorityBonuses = new() { ["Economy"] = 0.05 }, ResearchBonuses = new() { ["Energy"] = 0.1 }, MiningBonus = 0.02, Missions = ["Purge"], Project = "Project B", RequiresTraits = ["Loyal"], ProhibitsTraits = ["Pacifist"], RequiresNation = "Japan", Unknown = { "councilor" } } } },
                    Habs = { new OfferedItem { Name = "Base", Id = 7, CanAdd = true } }, Projects = { new OfferedItem { Name = "Project A", DataName = "Project_A" } },
                },
                Treaties = { new OfferedItem { Name = "NAP", CanAdd = true } },
            }, Answer = "Fair.", CanAccept = true, TheirOffer = true, Attitude = "Tolerant" },
        MissionPhase = "assigning",
        MissionBeingAssigned = new AssignedMission
        {
            Councilor = new Ref { Id = 6001, Name = AwkwardName }, Mission = "Investigate", MissionName = "Investigate Councilor",
            Target = new Shown { Kind = "councilor", Name = "Unknown (Abidjan)" }, Resource = "Operations", Spend = 0.5,
        },
        AssignedMissions = { new AssignedMission { Councilor = new Ref { Id = 6002, Name = "Bo" }, Mission = "Rest", MissionName = "Rest" } },
        WithoutMission = { new Ref { Id = 6001, Name = AwkwardName } },
    };

    private static LogDoc EmptyLog() => new() { ModVersion = "0.1.0", Session = "session-2", GameDate = "2026-01-01" };

    // Two entries are equal in all but their number.
    private static LogDoc FullLog() => new()
    {
        ModVersion = "0.1.0",
        Session = "session-1",
        CampaignId = "00c0ffee00c0ffee",
        GameDate = "2027-03-01",
        KeptFrom = "2027-02-15",
        Entries =
        {
            new LogEntry { Number = 5, Date = "2027-03-01", Kind = "choice", Text = "Zoë asks.", Report = "Zoë asks: \"What now?\"" },
            new LogEntry { Number = 3, Date = "2027-03-01", Kind = "mission", Text = "Ann rolled a Success.", Report = "It worked.", Outcome = "Success" },
            new LogEntry { Number = 2, Date = "2027-02-27", Kind = "hab_module_destroyed", Text = "A module was destroyed." },
            new LogEntry { Number = 1, Date = "2027-02-27", Kind = "hab_module_destroyed", Text = "A module was destroyed." },
            new LogEntry { Number = 4, Date = "2027-02-15", Kind = "other", Text = "An army was built." },
            new LogEntry { Number = 6, Date = "2027-02-15", Kind = "trade", Text = "A trade.", Trade = new MadeTrade { Deal = new Deal { Faction = new Ref { Id = 4002, Name = "Humanity First" }, Give = { new DealItem { Kind = "resource", Name = "Influence", Amount = 5 } }, Get = { new DealItem { Kind = "org", Name = "Org \"B\"", Id = 9 } }, Treaty = "NAP", ExchangeIntel = true, ImprovesRelations = true } } },
            new LogEntry { Number = 7, Date = "2027-02-15", Kind = "trade", Text = "A trade.", Trade = new MadeTrade { Deal = new Deal { Faction = new Ref { Id = 4002, Name = "Humanity First" }, Give = { new DealItem { Kind = "resource", Name = "Influence", Amount = 5 } }, Get = { new DealItem { Kind = "org", Name = "Org \"B\"", Id = 9 } }, ExchangeIntel = true, ImprovesRelations = true }, Completed = true } },
        },
        Payments = [new Payment { Date = "2027-02-15", Reason = "trade", Resource = "Influence", Amount = -5.5 }],
    };

    private static OddsDoc EmptyOdds() => new() { Session = "session-2", GameDate = "2026-01-01", Complete = true, Cap = 20000 };
}
