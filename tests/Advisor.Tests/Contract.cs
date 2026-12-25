using System.Text.Json;
using Json.Schema;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

// The shared contract files, and documents that exercise the whole model.
internal static class Contract
{
    private static readonly string Folder = Find();
    private static readonly JsonSchema SnapshotSchema = Load("snapshot.schema.json");
    private static readonly JsonSchema OddsSchema = Load("odds.schema.json");
    private static readonly JsonSchema ScreenSchema = Load("screen.schema.json");
    private static readonly JsonSchema LogSchema = Load("log.schema.json");

    public static string Sample(string name) => File.ReadAllText(Path.Combine(Folder, "samples", name));

    public static void AssertValidSnapshot(string json) => AssertValid(SnapshotSchema, json);

    public static void AssertValidOdds(string json) => AssertValid(OddsSchema, json);

    public static void AssertValidScreen(string json) => AssertValid(ScreenSchema, json);

    public static void AssertValidLog(string json) => AssertValid(LogSchema, json);

    private static void AssertValid(JsonSchema schema, string json)
    {
        using var document = JsonDocument.Parse(json);
        var result = schema.Evaluate(document.RootElement, new EvaluationOptions
        {
            OutputFormat = OutputFormat.List,
            RequireFormatValidation = true,
        });
        var problems = (result.Details ?? [])
            .Where(d => d.Errors != null)
            .SelectMany(d => d.Errors!.Select(e => $"{d.InstanceLocation}: {e.Value}"));
        Assert.True(result.IsValid, "The document breaks the contract:\n" + string.Join("\n", problems));
    }

    private static JsonSchema Load(string name) => JsonSchema.FromText(File.ReadAllText(Path.Combine(Folder, name)));

    private static string Find()
    {
        for (var folder = new DirectoryInfo(AppContext.BaseDirectory); folder != null; folder = folder.Parent)
        {
            var contract = Path.Combine(folder.FullName, "contract");
            if (File.Exists(Path.Combine(contract, "snapshot.schema.json"))) return contract;
        }
        throw new DirectoryNotFoundException("No contract/ folder above the test binaries.");
    }

    private static Ref Ref(int id, string name) => new() { Id = id, Name = name };

    // Every field has a value and every list an item.
    public static SnapshotDoc FilledSnapshot() => new()
    {
        ModVersion = "0.1.0",
        GameVersion = "1.0.0",
        CampaignId = "00c0ffee00c0ffee",
        SessionStartDate = "2027-02-27",
        Session = "s",
        PassStartDate = "2027-03-14",
        GameDate = "2027-03-15",
        PlayerFaction = Ref(1, "The Resistance"),
        MissionPhaseActive = true,
        Notes = { "note" },
        Factions = FilledFactions(),
        Nations = FilledNations(),
        Councilors = FilledCouncilors(),
        Habs = FilledHabs(),
        Fleets = FilledFleets(),
        SpaceBodies = FilledSpaceBodies(),
        Orgs = FilledOrgs(),
        OtherOrgs =
        [
            new OtherOrg
            {
                Faction = Ref(4, "Humanity First"), SeenIn = "councilor_panel",
                Org = new Org { Id = 11, Name = "Their Org", Tier = 1, Place = "councilor", Councilor = Ref(8, "Bo"), Active = true, Cost = new() { ["Money"] = 1 }, MonthlyIncome = new() { ["Money"] = 12.5 }, Attributes = new() { ["Command"] = 2 }, PriorityBonuses = new() { ["Economy"] = 0.05 }, ResearchBonuses = new() { ["Energy"] = 0.1 }, MiningBonus = 0.02, Missions = ["Purge"], Project = "Project B", RequiresTraits = ["Loyal"], ProhibitsTraits = ["Pacifist"], RequiresNation = "Japan", CanTake = [Ref(6, "Ann")], Unknown = { "x" } },
            },
        ],
        Research = FilledResearch(),
        Alien = new Alien
        {
            ThreatLights = 2,
            KnownSites = { new AlienSite { Region = "Siberia", Kind = "Landing" } },
            Unknown = { "x" },
        },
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
        Federations = [new Federation { Id = 11, Name = "Union", Leader = Ref(3, "Japan"), Members = [Ref(3, "Japan"), Ref(2, "South Korea")], LeaderCanVeto = true }],
        PlayerObjectives =
        [
            new PlayerObjective
            {
                Name = "First steps", Type = "Milestone", Text = "Found a base.",
                Needs = [new Needed { Kind = "tech", DataName = "TechA", Name = "Tech A", Or = "Project_B" }], Count = 5, Progress = 2,
            },
        ],
    };

    private static List<Faction> FilledFactions() =>
    [
        new Faction
        {
            Id = 1, Name = "The Resistance", IsPlayer = true, IsAlien = false,
            Resources = new() { ["Money"] = 1.5, ["Boost"] = 2 },
            MonthlyIncome = new() { ["Money"] = -0.5, ["Research"] = 3 },
            MissionControlUsed = 14, MissionControlCapacity = 20, ControlPointCapacity = 148, ControlPointUse = 36.46,
            CurrentProjects = ["Project_A"], CompletedProjects = ["Project_B"], Objectives = ["Objective"], Treaties = ["Truce"], PoolOrgs = ["Pool Org"],
            Unknown = { "resources.Antimatter" },
        },
    ];

    private static List<Nation> FilledNations() =>
    [
        new Nation
        {
            Id = 2, Name = "South Korea", Gdp = 2.5e12, PerCapitaGdp = 49020, Population = 51e6, Democracy = 8,
            Education = 10, Inequality = 3, Cohesion = 4.5, Unrest = 1.5, Sustainability = 1.2, MilitaryTech = 5.2, ControlPointCost = 18.23,
            NuclearWeapons = 1, Armies = 2, ResearchMonth = 310, InvestmentPointsMonth = 66.12, UnrestRestValue = 3.4, UnrestChangeMonth = 0.5,
            DirectInvestmentLimit = 95, DirectInvestmentLeft = 83, DirectInvestment = [new InvestmentPrice { Priority = "Economy", Cost = { ["Money"] = 64.4 }, CanBuy = 83 }],
            BoostMonth = 2.5, FundingMonth = 45,
            Federation = Ref(11, "Union"), BoostMonthShared = 1.25, FundingMonthShared = 30.5, FundingLimitMonth = 120, SpaceProgram = true,
            BoostPerCompletion = 0.0333, BoostPerCompletionLow = 0.0183, PriorityProgress = new() { ["Boost"] = 1.5 }, Regions = ["Seoul"], Navies = 1, NaviesMax = 2, CanLeaveFederation = false, LeaveFederationBlockedBy = ["It leads."],
            MissionControl = 3, ExecutiveFaction = Ref(1, "The Resistance"),
            ControlPoints =
            {
                new ControlPoint { Faction = Ref(1, "The Resistance"), Type = "MassMedia", Executive = true, Defended = true, BenefitsDisabled = true, DisabledUntil = "2027-04-14", DefendedUntil = "2027-09-14", Priorities = new() { ["Economy"] = 1 } },
            },
            PublicOpinion = { ["The Resistance"] = 0.31, ["Undecided"] = 0.69 },
            Wars = { Ref(3, "North Korea") }, Allies = { Ref(4, "Japan") }, Rivals = { Ref(5, "China") },
            Unknown = { "x" },
        },
    ];

    private static List<Councilor> FilledCouncilors() =>
    [
        new Councilor
        {
            Id = 6, Name = "Ann", IsMine = true, Faction = Ref(1, "The Resistance"), Job = "Spy", Location = "Seoul",
            Attributes = new() { ["Loyalty"] = 9 }, Traits = ["Loyal"], Orgs = ["Org"], Missions = ["Advise"],
            CurrentMission = "Advise", MissionTarget = "South Korea", Turned = false, Unknown = { "attributes.Security" },
            Xp = 12,
            Augmentations =
            [
                new Augmentation { Attribute = "Command", Gains = "Leader", Loses = "Officer", Xp = 20, Cost = new() { ["Money"] = 50 }, Affordable = true },
            ],
        },
    ];

    private static List<Hab> FilledHabs() =>
    [
        new Hab
        {
            Id = 7, Name = "Alpha", Faction = Ref(1, "The Resistance"), Type = "Station", Tier = 1,
            Location = "Low Earth Orbit", Modules = ["Core"], UnderConstruction = [new Construction { Module = "Core", Completion = "2027-04-02" }], Unknown = { "x" },
        },
    ];

    private static List<Fleet> FilledFleets() =>
    [
        new Fleet
        {
            Id = 8, Name = "First Fleet", Faction = Ref(1, "The Resistance"), Location = "Alpha", Destination = "Mars",
            ShipCount = 2, ShipClasses = ["Gunship", "Gunship"], DeltaVKps = 12.5, Arrival = "2027-06-01", Unknown = { "x" },
        },
    ];

    private static List<SpaceBody> FilledSpaceBodies() =>
    [
        new SpaceBody
        {
            Id = 10, Name = "Luna", Orbits = "Earth", Survey = "done", SurveyDue = "2027-03-01", CanSendProbe = true, MineBoost = 18.42,
            Launches =
            [
                new Launch { Kind = "probe", To = "Luna", Cost = new() { ["Boost"] = 1.1, ["Money"] = 7.5 }, Days = 20 },
                new Launch { Kind = "outpost", To = "Crater", Cost = new() { ["Boost"] = 5.1 }, Days = 34.5 },
            ],
            Sites =
            [
                new HabSite
                {
                    Site = "Crater", Irradiated = true, MonthlyOutput = new() { ["Water"] = 1.5 }, LowestOutput = new() { ["Metals"] = 1 }, HighestOutput = new() { ["Metals"] = 2.5 },
                    Base = Ref(7, "Base"), BaseOwner = Ref(4, "Us"), Free = false, Outpost = new OutpostPrice { Cost = new() { ["Boost"] = 6.6, ["Money"] = 15.4 }, Days = 34.5 }, Unknown = { "x" },
                },
            ],
            Unknown = { "y" },
        },
    ];

    private static List<Org> FilledOrgs() =>
    [
        new Org
        {
            Id = 9, Name = "Org", Tier = 2, Place = "market", Councilor = Ref(6, "Ann"), Active = true,
            Cost = new() { ["Money"] = 120 },
            MonthlyIncome = new() { ["Money"] = 12.5 }, Attributes = new() { ["Persuasion"] = 2, ["Security"] = -1 },
            PriorityBonuses = new() { ["Economy"] = 0.05 }, ResearchBonuses = new() { ["Energy"] = 0.1 }, MiningBonus = 0.02,
            Missions = ["Purge"], Project = "Project B", RequiresTraits = ["Loyal"], ProhibitsTraits = [], RequiresNation = "Japan",
            CanTake = [Ref(6, "Ann")], Unknown = { "x" },
        },
    ];

    private static Research FilledResearch() => new()
    {
        Techs = { new Tech { DataName = "TechA", Name = "Tech A", Progress = 10, Cost = 100, Leader = Ref(1, "The Resistance"), Contributions = new() { ["The Resistance"] = 10, ["Humanity First"] = 0 }, MyWeight = 3, MyShare = 0.75 } },
        FinishedTechs = { "TechB" },
        MyProjects = { new Project { DataName = "Project_A", Name = "Project A", Progress = 1, Cost = 2, MyWeight = 1, MyShare = 0.25, SlotNumber = 1, Paused = false, Completed = false } },
        ProjectSlots = new() { new ProjectSlot { SlotNumber = 1, OpenedBy = "always", Open = true, Project = "Project_A", NeedsPick = false } },
        AvailableProjects = { "Project_C" },
        CompletedProjects = { "Project_B" },
        VisibleProjects = { "Project_D" },
    };

    // Only what the contract requires: every nullable field is null and every inner list empty.
    public static SnapshotDoc SparseSnapshot() => new()
    {
        ModVersion = "0.1.0",
        GameVersion = "1.0.0",
        Session = "s",
        PassStartDate = "2027-03-14",
        GameDate = "2027-03-15",
        PlayerFaction = Ref(1, "The Resistance"),
        Factions = { new Faction { Id = 1, Name = "The Resistance" } },
        Nations = { new Nation { Id = 2, Name = "South Korea", ControlPoints = { new ControlPoint { Type = "MassMedia" } } } },
        Councilors = { new Councilor { Id = 6, Name = "Unknown" } },
        Habs = { new Hab { Id = 7, Name = "Alpha", Type = "Base", Location = "Mars" } },
        Fleets = { new Fleet { Id = 8, Name = "Unknown" } },
        SpaceBodies = [new SpaceBody { Id = 10, Name = "Luna", Survey = "none", Sites = { new HabSite { Site = "Crater" } } }],
        Orgs = [new Org { Id = 9, Name = "Org", Place = "market" }],
        Research = { Techs = { new Tech { DataName = "TechA", Name = "Tech A" } } },
    };

    public static ScreenDoc FilledScreen() => new()
    {
        Session = "s",
        GameDate = "2027-03-15",
        Paused = false,
        Speed = "Fast",
        WaitingForAnswer = false,
        Screen = "council",
        Tab = "councilors",
        OwnPanel = new Shown { Kind = "councilor", Id = 6, Name = "Ann" },
        DetailPanel = new Shown { Kind = "region", Id = 21, Name = "Seoul (South Korea)", Nation = Ref(2, "South Korea") },
        Chosen = { new Shown { Kind = "project", Name = "Project A", DataName = "Project_A" } },
        Dialogs = { new Dialog { Kind = "message", Title = "Crackdown" }, new Dialog { Kind = "codex" } },
        Choice = new Choice
        {
            Text = "What now?",
            Options = { new ChoiceOption { Label = "Pay.", Detail = "Costs: 10 Operations", Available = true }, new ChoiceOption { Label = "Wait." } },
        },
        Trade = new Trade { Deal = new Deal { Faction = Ref(4, "Humanity First"), Give = { new DealItem { Kind = "resource", Name = "Influence", Amount = 5 } }, Get = { new DealItem { Kind = "org", Name = "Org", Id = 9 } }, Treaty = "NAP", ExchangeIntel = true, ImprovesRelations = true }, Offers = new TradeOffers
            {
                Mine = new TradeSide { Unknown = { "resources", "limits" } },
                Theirs = new TradeSide
                {
                    Resources = new() { ["Money"] = 120 }, Limits = new() { ["Money"] = 48 }, Orgs = { new OfferedOrg { CanAdd = true, Org = new Org { Id = 9, Name = "Org", Tier = 1, Place = "pool", MonthlyIncome = new() { ["Money"] = 12.5 }, Attributes = new() { ["Command"] = 2 }, PriorityBonuses = new() { ["Economy"] = 0.05 }, ResearchBonuses = new() { ["Energy"] = 0.1 }, MiningBonus = 0.02, Missions = ["Purge"], Project = "Project B", RequiresTraits = ["Loyal"], ProhibitsTraits = ["Pacifist"], RequiresNation = "Japan", } } },
                    Habs = { new OfferedItem { Name = "Base", Id = 7, CanAdd = true } }, Projects = { new OfferedItem { Name = "Project A", DataName = "Project_A" } },
                },
                Treaties = { new OfferedItem { Name = "NAP", CanAdd = true } },
            }, Answer = "Fair.", CanAccept = true, TheirOffer = true, Attitude = "Tolerant" },
        MissionPhase = "assigning",
        MissionBeingAssigned = new AssignedMission
        {
            Councilor = Ref(6, "Ann"), Mission = "GainInfluence", MissionName = "Control Nation",
            Target = new Shown { Kind = "nation", Id = 2, Name = "South Korea" }, Resource = "Influence", Spend = 8,
        },
        AssignedMissions = { new AssignedMission { Councilor = Ref(7, "Bo"), Mission = "Rest", MissionName = "Rest" } },
        WithoutMission = { Ref(6, "Ann") },
    };

    // Only what the contract requires.
    public static ScreenDoc SparseScreen() => new() { Session = "s", GameDate = "2027-03-15" };

    public static LogDoc FilledLog() => new()
    {
        ModVersion = "0.1.0",
        Session = "s",
        CampaignId = "00c0ffee00c0ffee",
        GameDate = "2027-03-15",
        KeptFrom = "2027-02-15",
        Entries =
        {
            new LogEntry { Number = 2, Date = "2027-03-01", Kind = "mission", Text = "Ann rolled a Success.", Report = "It worked.", Outcome = "Success" },
            new LogEntry { Number = 1, Date = "2027-02-15", Kind = "other", Text = "A coup." },
            new LogEntry { Number = 3, Date = "2027-02-15", Kind = "trade", Text = "A trade.", Trade = new MadeTrade { Deal = new Deal { Faction = Ref(4, "Humanity First"), Give = { new DealItem { Kind = "resource", Name = "Influence", Amount = 5 } }, Get = { new DealItem { Kind = "org", Name = "Org", Id = 9 } }, Treaty = "NAP", ExchangeIntel = true, ImprovesRelations = true }, Completed = true } },
        },
        Payments = [new Payment { Date = "2027-02-15", Reason = "trade", Resource = "Influence", Amount = -5 }],
    };

    // Only what the contract requires.
    public static LogDoc SparseLog() => new() { ModVersion = "0.1.0", Session = "s", GameDate = "2027-03-15" };

    public static OddsDoc FilledOdds() => new()
    {
        Session = "s",
        GameDate = "2027-03-15",
        Complete = false,
        Evaluations = 2,
        Cap = 2,
        Entries =
        {
            new Entry
            {
                Councilor = Ref(6, "Ann"), Mission = "GainInfluence", MissionName = "Control Nation", Target = Ref(2, "South Korea"),
                Certain = false, Resource = "Influence",
                Chances = { new Chance { Spend = 0, Value = 0.12 }, new Chance { Spend = 8, Value = 0.32, WorkedOut = true }, new Chance { Spend = 16, Value = 0.41 }, new Chance { Spend = 32, Value = 0.5, WorkedOut = true, AboveStock = true } },
            },
            new Entry
            {
                Councilor = Ref(6, "Ann"), Mission = "Rest", MissionName = "Rest", Target = Ref(2, "South Korea"),
                Certain = true, Resource = null, Chances = { new Chance { Spend = 0, Value = 1 } },
            },
        },
        SkippedMissions = { new SkippedMission { Councilor = Ref(6, "Ann"), Mission = "ResistWin", MissionName = "Close the Gate" } },
        NotComputed =
        {
            new NotComputed { Councilor = Ref(6, "Ann"), Mission = "GainInfluence", MissionName = "Control Nation", SpendLevel = SpendLevel.Zero, TargetsMissing = 1 },
            new NotComputed { Councilor = Ref(6, "Ann"), Mission = "GainInfluence", MissionName = "Control Nation", SpendLevel = SpendLevel.Max, TargetsMissing = 1 },
            new NotComputed { Councilor = Ref(6, "Ann"), Mission = "GainInfluence", MissionName = "Control Nation", SpendLevel = SpendLevel.Half, TargetsMissing = 1 },
            new NotComputed { Councilor = Ref(6, "Ann"), Mission = "GainInfluence", MissionName = "Control Nation", SpendLevel = SpendLevel.Quarter, TargetsMissing = 1 },
        },
    };
}
