//! The tooltips and constants that `lookup_rules` shows, one by one, so that a
//! game update adds nothing until someone has checked that it gives nothing away.

/// What the game puts in place of `{0}`, `{1}` and so on. Each was read from the
/// method that shows the tooltip, named beside it.
pub enum Param {
    /// A constant that has this name in `TIGlobalConfig.json`, if it is there.
    Config(&'static str),
    /// Like `Config`, for the Investment Points that complete a priority once.
    Points(&'static str),
    /// It differs between nations.
    Nation,
    /// The same word or icon every time.
    Word(&'static str),
}

pub struct Line {
    /// What the text is about, or when it applies. Can be empty.
    pub label: &'static str,
    pub key: &'static str,
    pub params: &'static [Param],
}

pub struct Tooltip {
    pub title: &'static str,
    pub lines: &'static [Line],
}

pub struct Constant {
    pub label: &'static str,
    /// Its name in `TIGlobalConfig.json`.
    pub name: &'static str,
    /// The codex entry about it. The constant is shown only if the entry is.
    pub codex_entry: Option<&'static str>,
}

pub struct Constants {
    pub title: &'static str,
    /// What the values are, and what they are used for.
    pub meaning: &'static str,
    pub items: &'static [Constant],
}

const fn line(key: &'static str) -> Line {
    filled(key, &[])
}

const fn filled(key: &'static str, params: &'static [Param]) -> Line {
    Line {
        label: "",
        key,
        params,
    }
}

const fn labelled(label: &'static str, key: &'static str) -> Line {
    labelled_filled(label, key, &[])
}

const fn labelled_filled(label: &'static str, key: &'static str, params: &'static [Param]) -> Line {
    Line { label, key, params }
}

const fn constant(label: &'static str, name: &'static str) -> Constant {
    Constant {
        label,
        name,
        codex_entry: None,
    }
}

use Param::{Config, Nation, Points, Word};

pub const TOOLTIPS: &[Tooltip] = &[
    // UINation.en, filled by NationInfoController.Build*Tooltip.
    Tooltip {
        title: "Investment Points",
        lines: &[
            line("UI.Nation.InvestmentPoints"),
            labelled_filled(
                "If it has armies at home",
                "UI.Nation.HomeArmiesPenalty",
                &[Config("nationalInvestmentArmyFactorHome"), Nation],
            ),
            labelled_filled(
                "If it has armies away or busy",
                "UI.Nation.AwayArmiesPenalty",
                &[Config("nationalInvestmentArmyFactorAway"), Nation],
            ),
            labelled_filled(
                "If it has navies",
                "UI.Nation.NaviesPenalty",
                &[Config("nationalInvestmentNavyFactor"), Nation],
            ),
            labelled_filled(
                "If enemies occupy regions",
                "UI.Nation.IPOccupationPenalty",
                &[Nation],
            ),
            labelled_filled(
                "If unrest is high enough",
                "UI.Nation.IPUnrestPenalty",
                &[Nation],
            ),
        ],
    },
    Tooltip {
        title: "Direct investment",
        lines: &[
            line("UI.Nation.Help"),
            labelled(
                "Only in a nation that your faction liberated recently",
                "UI.Nation.DI.NoInfluence",
            ),
        ],
    },
    // The first text of each is also in the codex, inside "Nation Stats".
    Tooltip {
        title: "Unrest",
        lines: &[
            line("UI.Nation.UnrestHelp1"),
            filled("UI.Nation.UnrestHelp2", &[Nation, Points("priority_OPP")]),
        ],
    },
    Tooltip {
        title: "Cohesion",
        lines: &[
            line("UI.Nation.CohesionHelp1"),
            filled(
                "UI.Nation.CohesionHelp2",
                &[
                    Nation,
                    Points("priority_UNI"),
                    Nation,
                    Points("priority_KNO"),
                ],
            ),
        ],
    },
    Tooltip {
        title: "Rest values of unrest and cohesion",
        lines: &[filled(
            "UI.Nation.MovingToRestState",
            &[Word("unrest or cohesion"), Nation, Nation],
        )],
    },
    Tooltip {
        title: "Inequality",
        lines: &[
            line("UI.Nation.InequalityHelp1"),
            filled(
                "UI.Nation.InequalityHelp2",
                &[Nation, Points("priority_WEL")],
            ),
        ],
    },
    Tooltip {
        title: "GDP and per capita GDP",
        lines: &[
            line("UI.Nation.GDPHelp1"),
            line("UI.Nation.PerCapitaGDPHelp1"),
        ],
    },
    Tooltip {
        title: "Democracy (Government score)",
        lines: &[
            line("UI.Nation.DemocracyHelp1"),
            filled(
                "UI.Nation.DemocracyHelp2",
                &[
                    Nation,
                    Points("priority_DEM"),
                    Nation,
                    Points("priority_OPP"),
                    Nation,
                    Points("priority_SPO"),
                ],
            ),
        ],
    },
    Tooltip {
        title: "Miltech",
        lines: &[
            line("UI.Nation.MiltechHelp1"),
            filled(
                "UI.Nation.MiltechHelp2",
                &[Nation, Points("priority_MIL"), Nation],
            ),
        ],
    },
    // The codex misses this one: its line has a misspelt key.
    Tooltip {
        title: "Sustainability",
        lines: &[
            line("UI.Nation.SustainabilityHelp1"),
            filled(
                "UI.Nation.SustainabilityHelp2",
                &[
                    Nation,
                    Points("priority_ENV"),
                    // TINationState.BestCurrentSustainabilityValue is static, and only
                    // global techs have effects on it.
                    Word("(the same for every nation; global techs raise it)"),
                    Nation,
                    Points("priority_SPO"),
                ],
            ),
        ],
    },
    Tooltip {
        title: "National research",
        lines: &[line("UI.Nation.ResearchDescription")],
    },
    Tooltip {
        title: "Population growth",
        lines: &[filled("UI.Nation.PopulationGrowth", &[Nation, Nation])],
    },
    Tooltip {
        title: "Shifting public opinion",
        lines: &[
            line("UI.Nation.PublicOpinionHelp1"),
            line("UI.Nation.PublicOpinionHelp2"),
        ],
    },
    Tooltip {
        title: "Control point types",
        lines: &[
            labelled("Executive", "UI.Nation.Executive"),
            labelled("Legislature", "UI.Nation.Legislature"),
            labelled("The Party", "UI.Nation.TheParty"),
            labelled("Oligarchs", "UI.Nation.Oligarchs"),
            labelled("Aristocracy", "UI.Nation.Aristocracy"),
            labelled("National Industries", "UI.Nation.NationalIndustries"),
            labelled("Corporations", "UI.Nation.Corporations"),
            labelled("Trade Unions", "UI.Nation.TradeUnions"),
            labelled("Mass Media", "UI.Nation.MassMedia"),
            labelled("Religion", "UI.Nation.Religion"),
            labelled("Security Apparatus", "UI.Nation.SecurityApparatus"),
            labelled("Bureaucracy", "UI.Nation.Bureaucracy"),
            labelled("Regional Authorities", "UI.Nation.RegionalAuthorities"),
            labelled("Identity Blocs", "UI.Nation.IdentityBlocs"),
            labelled("Warlords", "UI.Nation.Warlords"),
            labelled("Financial Sector", "UI.Nation.FinancialSector"),
            labelled("Knowledge Sector", "UI.Nation.KnowledgeSector"),
            labelled("Defense Sector", "UI.Nation.DefenseSector"),
            labelled("Extractive Sector", "UI.Nation.ExtractiveSector"),
        ],
    },
    // NationInfoController.ControlPointTooltip and OpenSelfDisablePanel.
    Tooltip {
        title: "Crackdown, defense and abandonment of control points",
        lines: &[
            labelled_filled(
                "After a Crackdown, or when abandoned",
                "UI.Nation.ControlPointHelpCrackdown",
                &[
                    Word("the date shown in the game"),
                    Config("armyCrackdownMalus"),
                ],
            ),
            labelled_filled(
                "After Defend Interests",
                "UI.Nation.ControlPointHelpDefend",
                &[Word("the date shown in the game")],
            ),
            labelled("Executive", "UI.Nation.ControlPointHelpExecutive"),
            labelled(
                "To abandon control points",
                "UI.Nation.DisableControlPointTip",
            ),
            labelled_filled(
                "When abandoning them",
                "UI.Nation.DisableControlPointsText",
                &[Config("selfDisableControlPointDuration_months")],
            ),
        ],
    },
    Tooltip {
        title: "Region types",
        lines: &[
            filled("UI.Nation.RegionCapital", &[Word("its nation")]),
            line("UI.Nation.RegionResource"),
            line("UI.Nation.RegionOil"),
            line("UI.Nation.RegionColony"),
            line("UI.Nation.RegionEcoVulnerable"),
            line("UI.Nation.RegionEcoBeneficiary"),
            line("UI.Nation.RegionRugged"),
        ],
    },
    Tooltip {
        title: "Hostile claims",
        lines: &[
            labelled(
                "For a region under a hostile claim",
                "UI.Nation.HostileClaim",
            ),
            labelled(
                "If the claim itself is hostile, or the nation broke away",
                "UI.Nation.HostileClaim_Reason2",
            ),
            // TINationState.WillBeHostileExplanation
            labelled_filled(
                "If the annexing nation is less democratic by at least this much",
                "UI.Nation.HostileClaim_Reason3",
                &[Config("democracyDecreaseToMakeHostileClaim")],
            ),
        ],
    },
    Tooltip {
        title: "Breakaway nations",
        lines: &[filled(
            "UI.Nation.BreakawayTooltip",
            &[Word("A breakaway nation"), Word("its parent nation")],
        )],
    },
    // UICouncilor.en
    Tooltip {
        title: "Traitors on your council",
        lines: &[
            labelled("If a councilor is a traitor", "UI.Councilor.AddressTraitor"),
            line("UI.Councilor.LastKnownLoyaltyPreTip"),
        ],
    },
    Tooltip {
        title: "Detained councilors",
        lines: &[labelled(
            "If a councilor is detained",
            "UI.Councilor.AddressDetained",
        )],
    },
    // TIFactionState.get_goToGroundMission names the mission.
    Tooltip {
        title: "Factions that have detected a councilor",
        lines: &[filled(
            "UI.Councilor.TrackingMeTip",
            &[Word("Go to Ground")],
        )],
    },
    Tooltip {
        title: "Org tier",
        lines: &[line("UI.OrgTargeting.Tier")],
    },
    // UIHabs.en
    Tooltip {
        title: "Unpowered hab modules",
        lines: &[
            labelled("If a module is shut down", "UI.Habs.UnpoweredHelp"),
            labelled(
                "If the hab cannot power a module",
                "UI.Habs.InsufficientPowerHelp",
            ),
        ],
    },
    Tooltip {
        title: "Building and replacing hab modules",
        lines: &[
            labelled(
                "If a hab is attacked or being decommissioned",
                "UI.Habs.CantBuild",
            ),
            // HabitatsScreenController.PopupModuleManagement
            labelled_filled(
                "When replacing a module that is not being upgraded",
                "UI.Habs.NotUpgrade",
                &[Word("module")],
            ),
            labelled(
                "If a template has solar modules",
                "UI.Habs.SolarPowerWarning",
            ),
        ],
    },
    // UIFleets.en
    Tooltip {
        title: "Cruise Delta-V",
        lines: &[line("UI.Fleets.CruiseDeltaVTab.Description")],
    },
    Tooltip {
        title: "Ship acceleration and turning",
        lines: &[
            labelled(
                "Cruise acceleration",
                "UI.Fleets.CruiseAccelerationTab.Description",
            ),
            labelled(
                "Combat acceleration",
                "UI.Fleets.CombatAccelerationTab.Description",
            ),
            labelled("Turn rate", "UI.Fleets.TurnRateTab.Description"),
        ],
    },
    Tooltip {
        title: "Heat sinks, batteries and damage control",
        lines: &[
            labelled("Heat sinks", "UI.Fleets.HeatSinkCapacityTab.Description"),
            labelled("Batteries", "UI.Fleets.BatteryCapacityTab.Description"),
            labelled("Damage control", "UI.Fleets.DamConCrew.Description"),
        ],
    },
    Tooltip {
        title: "Nose, lateral and tail armor",
        lines: &[
            line("UI.Fleets.NoseArmor.Description"),
            line("UI.Fleets.LateralArmor.Description"),
            line("UI.Fleets.TailArmor.Description"),
        ],
    },
    Tooltip {
        title: "Ship design requirements",
        lines: &[
            line("UI.Fleets.SaveRequirement"),
            line("UI.Fleets.NoseHardPoint.Description"),
            line("UI.Fleets.HullHardPoint.Description"),
        ],
    },
    Tooltip {
        title: "Ship costs and refits",
        lines: &[
            labelled(
                "Construction cost",
                "UI.Fleets.ConstructionCostTab.Description",
            ),
            labelled(
                "Construction time",
                "UI.Fleets.ConstructionTimeTab.Description",
            ),
            labelled("Maintenance", "UI.Fleets.MaintenanceCostTab.Description"),
            labelled("Refits", "UI.Fleets.RefitRefuelWarning"),
        ],
    },
    // UIScience.en
    Tooltip {
        title: "Extra project slots",
        lines: &[
            line("UI.Science.OrgProjectRequiredExplainer"),
            line("UI.Science.HabProjectRequiredExplainer"),
        ],
    },
    Tooltip {
        title: "Diminishing returns on research bonuses",
        lines: &[line("UI.Science.Panel.DiminishingReturns")],
    },
    Tooltip {
        title: "Who chooses the next tech",
        lines: &[line("UI.Science.LeaderTip")],
    },
    Tooltip {
        title: "Projects that only one faction can complete",
        lines: &[line("UI.Science.UniqueProject")],
    },
];

/// The names differ from what they stand for in places. `GetRequiredInvestmentPoints`
/// in `TIGlobalConfig` pairs each with its `PriorityType`: `priority_FLI` is the
/// spaceflight program, not fighters.
pub const CONSTANTS: &[Constants] = &[
    Constants {
        title: "Priority costs",
        meaning: "Investment Points that a nation must put into a priority to complete it once. A \
            campaign with a custom Investment Point multiplier divides them by it. Not every \
            priority is here: some costs are not in the game's data files, and a priority the \
            game does not show yet is left out.",
        items: &[
            constant("Economy", "priority_ECO"),
            constant("Welfare", "priority_WEL"),
            constant("Environment", "priority_ENV"),
            constant("Knowledge", "priority_KNO"),
            constant("Government", "priority_DEM"),
            constant("Unity", "priority_UNI"),
            constant("Military", "priority_MIL"),
            constant("Oppression", "priority_OPP"),
            constant("Spoils", "priority_SPO"),
            constant("Funding", "priority_DEV"),
            constant("Boost", "priority_BOO"),
            constant("Mission Control", "priority_MC"),
            constant("Found Space Program", "priority_FLI"),
            constant("Build Army", "priority_ARM"),
            constant("Build Navy", "priority_NAV"),
            constant("Develop Nuclear Weapon", "priority_NUC"),
            constant("Build Nuclear Weapons", "priority_NUK"),
            // TINationState.GetRequiredInvestmentPointsForPriority scales it.
            Constant {
                label: "Build Space Defenses (times 0.5 to 2, by the region's area)",
                name: "priority_DEF",
                codex_entry: Some("codex_priority_buildSpaceDefenses"),
            },
        ],
    },
    // TINationState.SetBaseInvestmentPoints_month and
    // TIArmyState.get_useHomeInvestmentFactor.
    Constants {
        title: "Army and navy upkeep",
        meaning: "Investment Points that each army or navy takes from its nation's monthly total. \
            An army with a navy costs both.",
        items: &[
            constant(
                "Army in its home region, idle and not fighting",
                "nationalInvestmentArmyFactorHome",
            ),
            constant(
                "Army that is away, on an operation, fighting, or in a fully occupied home region",
                "nationalInvestmentArmyFactorAway",
            ),
            constant("Navy", "nationalInvestmentNavyFactor"),
        ],
    },
    // TIRegionState.NationalGDPProportion
    Constants {
        title: "Region share of national GDP",
        meaning: "A region's share of its nation's GDP follows its population, multiplied by \
            these. A region of several kinds gets each of them.",
        items: &[
            constant("Core economic region", "coreEcoRegionGDPModifier"),
            constant("Mineral or oil region", "coreResourceRegionGDPModifier"),
            constant("Colony region", "colonyRegionGDPModifier"),
        ],
    },
];
