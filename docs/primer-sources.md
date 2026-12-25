# Sources of the game rules primer

Where each statement in `server/src/primer.md` and `server/src/primer-short.md`
comes from, so that a game update can be checked statement by statement. It does
not cover the statements marked [R] in `strategy.md`, `coaching.md` and
`decisions.md`. The methods behind `trade.md` are named in
`server/src/trade_value/model.rs` and `server/src/trade_window.rs`.

Game version: 1.0.65, the version string in the installed game's
`TerraInvicta_Data/globalgamemanagers`. The game folder had no mods enabled, so
no template was overridden.

Everything here comes from the game's files. Nothing was checked by running the
game.

How to read a source:

- `Type.Method 0x23528` is a method in `Assembly-CSharp.dll` and the address of
  its first instruction, as `tools/il.py dis Type.Method` prints it. Addresses
  move with every game build. Search by name first.
- `UI.Codex...` is a key in `StreamingAssets/Localization/en/`. The text itself is
  not copied here.
- `Something.json` is a file in `StreamingAssets/Templates/`. "Constructor" means
  the default in `TIGlobalConfig..ctor`, which `TIGlobalConfig.json` can override.

Where text and code disagree, the primer follows the code. See
"Text and code disagree" below.

## Odds worked by hand

D is the sum of the acting side's modifiers minus the sum of the defending
side's (`TIMissionResolution_Contested.Difficulty` 0x238bd).
`GetSuccessChance` 0x23528 returns 1 - 0.5 x 0.775^D for D >= 0, and
0.5 x 0.775^(-D) for D < 0.

1. D = 5. 0.775^5 = 0.27958. Half is 0.13979. 1 - 0.13979 = 0.8602, so 86.0%.
   Critical success: 8.6%. Critical failure: a tenth of 13.98%, so 1.4%.
2. The same contest after the target is defended: D = 5 - 10 = -5. The chance is
   0.5 x 0.27958 = 0.1398, so 14.0%. An even contest (D = 0, 50%) becomes
   D = -10: 0.775^10 = 0.07816, half is 3.9%.
3. Spending on a contest at D = -2: 0.775^2 = 0.600625, half is 30.0%. Spending
   16 Influence is step 5 (16 = 2^4), so D = 3: 0.775^3 = 0.46548,
   1 - 0.23274 = 76.7%. With Money the same step costs 160.

## Mission odds

| Statement | Source |
|---|---|
| The chance includes every modifier and the listed spend | `TIMissionResolution_Contested.GetAllModifiers` 0x235b4: template modifiers plus traits, faction effects and campaign difficulty. The mod exports the result of `GetSuccessChance` 0x23528 |
| The formula; 50% when even | `GetSuccessChance` 0x23528, `SumAttackingModifiers` 0x2381b, `SumDefendingModifiers` 0x23834. `UI.Codex.codex_missions2` agrees |
| A tenth of each side is critical | `GetMissionOutcome` 0x23454. `UI.Codex.codex_missions3` |
| Spending: cost doubles per step, x10 for Money | `TIMissionCost_Bonus.GetCost` 0x1bf8c; `TIMissionModifier_ResourceSpent.GetModifier` 0x20658 (1 + log2 of the spend); constructor `missionMoneyMultiplier` 10 |
| 7 steps usually | `TICouncilorState.MaxSliderSteps` 0xf62b1, constructor `initialMaxAllowedResourceSteps` 7; three projects in `TIProjectTemplate.json` add steps through `Effect_IncreaseMaxMissionSliderSteps`. `CurrentMaxSliderSteps` 0xf62e4 also limits it to the stockpile |
| Fixed-cost and free missions always succeed | `TIMissionTemplate.json`: their `resolutionMethod` is `TIMissionResolution_Automatic` |
| Attribute per mission | `TIMissionTemplate.json`, `TIMissionModifier_CouncilorAttackStat` in each `attackingModifiers`. Names from `TIMissionTemplate.en`. "Both Assault missions": Assault Alien Asset and Assault Enemy Space Asset |
| Chance worked out again at resolution | `TIMissionState.ResolveMission` 0x12eec0, call at 0x12f0c7 |
| Missions resolve before the next phase | `FinalizeCouncilorMissions.StaggerMissionResolutions` 0x2fc81c. `UI.Codex.codex_missions0` |
| Order | `resolutionOrder` in `TIMissionTemplate.json`: Defend Interests, Inspire, Protect Target (`Protect`), Advise, Contact, Surveil Location (`DetectCouncilActivity`) and Go To Ground 0; missions against councilors, orgs and projects 1; Crackdown, Coup, Public Campaign, Increase Unrest, Stabilize Nation 2; Set National Policy 3; Purge and Control Nation 4. `TIMissionState.get_getResolutionOrder` 0x12e980 adds 1 - chance, except in group 0. `FinalizeCouncilorMissions.StaggerMissionResolutions` 0x2fc81c sorts the missions of all factions together |
| A secretly turned councilor fails at 50% or less, and when assassinating a councilor of the faction they serve | `GetMissionOutcome` 0x2346d to 0x234a3 replaces a successful roll with a failing one. `autofailMissionsValue` is 0.5 in `TICouncilorState.InitWithTemplate` 0xf0b7c; `SetAutofailValueForTurnedCouncilorAction` changes it. `AutofailTurnedCouncilor` 0xf419c is the assassination case. `UI.Councilor.TurnedSlider` |

## Nations

| Statement | Source |
|---|---|
| Unrest, cohesion, democracy 0 to 10 | `TINationState.AddToUnrest` 0x142fe4, `AddToCohesion` 0x142118, `AddToDemocracy` 0x141fac |
| Inequality 1 to 9; education from 1, above 10 possible | `AddToInequality` 0x141644, `AddToEducation` 0x141e48 |
| Sustainability: higher is better, less greenhouse gas | `SustainabilityValueForDisplay` 0x141b70 (1 divided by the raw value, at most 10). `UI.Nation.SustainabilityHelp1` to `3` |
| Investment points | `SetBaseInvestmentPoints_month` 0x145808; `get_investmentPoints_unrestPenalty_frac` 0x1457b1; `get_investmentPoints_occupationPenalty_frac` 0x1457cf. An army costs 0.5 at home and 1 away, a navy 0.5. An Advise mission adds a share |
| Research | `get_research_month` 0x143738: factor 1.25 - \|cohesion - 5\| / 10, factor 1 - unrest squared / 100 |
| Unrest drifts to a level set by cohesion and GDP per person | `get_unrestRestState` 0x1432a0, `get_perCapitaGDPEffectOnUnrest`, `GetMonthlyUnrestMovement` 0x1435a8 (at most 0.25 a month in the usual case). Other terms exist |
| Inequality lowers cohesion | `get_cohesionRestState` 0x142814 |
| Military tech has a maximum that some global techs raise | `UI.Nation.MiltechHelp1`, `UI.Nation.MiltechHelp2`; clamp in `AddToMilitaryTechLevel` 0x143854; `AddToMaxMilitaryTechLevel` 0x1438ed through `Effect_IncreaseMaxArmyTechLevel` (+0.5), listed by nine techs in `TITechTemplate.json` |
| Supporters help missions | `TIMissionModifier_AttackerPopulationIdeology.GetModifier` 0x20810, listed for Purge, Control Nation (`GainInfluence`), Crackdown, Coup, Increase Unrest (`Unrest`) and Stabilize Nation in `TIMissionTemplate.json` |
| Supporters give Influence without points | `GetMonthlyCouncilResourceShare` 0x1453d4, summed over all nations in `TIFactionState.GetYearlyIncomeFromNations` 0x10e71c |
| Public Campaign: strength | `TIMissionEffect_Propaganda.ApplyEffect` 0x1d3fc: constructor `basePropagandaStrength` 10, doubled on a critical success; plus `TIFactionState.get_PropagandaBonus` 0x112a90 (habs in low Earth orbit with the module rule `LEOBonusPropagandaStrength`, constructor `maxLEOHabPropagandaStrengthBonus` 9); context `PublicCampaignStrength` (98), used by two effects in `TIEffectTemplate.json`, x1.15 and x1.25; plus `RandomRange(-3.5, 3.5)`. No screen shows an expected effect: only the result text gives the change afterwards |
| Public Campaign: who moves | `TINationState.PropagandaOnPop` 0x14ce7c. The nation is a sample of sqrt(population / 100) people. Each draws 0 to 100 and moves if that is at most the strength: distance 1, or up to 2 if the strength is more than 10 above the draw, on the map `ideologyCoordinates` in `TIFactionIdeologyTemplate.json`. They then hold the nearest view. The list of views one step away was worked out from those coordinates with a script. Not in the primer: a view held by more than (100 - democracy - (10 - cohesion))% gains nobody (`get_singleIdeaCap` 0x14ce50), and results in small nations are more random |
| Public Campaign: critical failure | Same method, strength min(-1, Persuasion - 11). A negative strength moves only the faction's own supporters. "Up to", because one who moves can still be nearest to the same view |
| Advise | `TIMissionEffect_Advise.ApplyEffect` 0x1f720; it ends at the start of the next mission phase, for every adviser: `TIMissionPhaseState.ContinueNewMissionPhase` > `StartofTurnBookkeeping` > `ClearAdvisingCouncilors`, and only then `StartofTurnBookkeeping` gives out repeat orders; cost and the condition of an own control point from `TIMissionTemplate.json`; `TINationState.GetAdvisingScore` 0x14cc10 (sorted, divided by 1, 2, 3); `TICouncilorState.AdvisingBonus` 0xf6fc6 (attribute / 100); used as factor 1 + bonus in `get_research_month` 0x143738 and `SetBaseInvestmentPoints_month` 0x145808, and added to `militaryTechLevel` in `TIArmyState`. `TIMissionResolution_Automatic`. The bonus of current advisers is in the investment and research tooltips of the nation screen; no screen shows it before the mission |

## Control points

| Statement | Source |
|---|---|
| 1 to 6 by GDP | Rounded (GDP in billions)^0.18 / 1.09, clamped; `TINationState.get_numControlPoints` 0x13d9c3 holds the result |
| Equal split | `GetInvestmentFromControlPoint` 0x14522d, `GetMonthlyMoneyIncomeFromControlPoint` 0x14523d, `GetMonthlyBoostIncomeFromControlPoint` 0x145278, `GetMonthlyResearchFromControlPoint` 0x1452cc. Mission control is split in whole units: `GetMissionControlFromControlPoint` 0x145294 |
| A federation pools Boost and Funding, and shares them by the cube of each member's control points | `TIFederationState.MemberPooledResource_Year` 0x13d228; `server/src/shares.rs` |
| Control Nation takes an unowned point | `TIMissionCondition_AvailableControlPoint.CanTarget` 0x19da8; `TIMissionEffect_GainOpenControlPoint.ApplyEffect` 0x1c348 |
| Purge takes another faction's point | `TIMissionTarget_OwnedControlPoint.ValidateSingleTarget` 0x24158; `TIMissionEffect_Purge.ApplyEffect` 0x1d56c |
| Executive needed for policy, and not disabled | `TIMissionCondition_ExecutiveControl.CanTarget` 0x1b140 |
| Who can target the executive | `TIControlPoint.CanBeAttacked` 0x13b2e8 |
| `defended` is +10 and expires | `TIMissionModifier_DefendedAsset.GetModifier` 0x210b8; `ResolveDefendControlPointEffect` 0x13c070. `UI.Nation.ControlPointHelpDefend` |
| `benefits_disabled` | Income methods above; `get_CurrentMaintenanceCost` 0x13c203 returns 0; `TIMissionModifier_DisabledControlPoint.GetModifier` 0x21004, for Purge; constructor `TIMissionModifier_DisabledControlPoint` -10 and `TIMissionModifier_AdditionalDisabledControlPoints` -5 |
| Crackdown lasts 1 month, 2 on a critical success | `TIMissionEffect_Crackdown.ApplyEffect` 0x1c4d8, 0x1c543 to 0x1c54c |
| A Crackdown ends `defended`; 20 or more for a later Purge | `TIControlPoint.ResolveCrackdownEffect` 0x13be5c calls `EndControlPointDefense`. +10 is lost and -10 is gained. `TIMissionModifier_OwnedControlPoint.GetModifier` 0x20f7c also drops the owner's council defence for a disabled point |
| Capacity | `TIFactionState.GetControlPointMaintenanceFreebieCap` 0x10e2d4; `TICouncilorState.get_controlPointCapacity` 0xf4b08; constructor `controlPointMaintenanceFreebies` 125; `controlPointCapacity` in `TIHabModuleTemplate.json`; projects with a `ControlPointMaintenance` effect. The base is a campaign setting and grows when factions are removed |
| `control_point_budget`, `control_point_cost` | `server/src/control_points.rs`, from `control_point_capacity`, `control_point_use` and `control_point_cost` in the snapshot. A file of an older mod lacks them, and the answer is then "not known: ask the player" |
| A disabled point uses no capacity | `GetBaselineControlPointMaintenanceCost(false)` leaves out points with `benefitsDisabled` |
| A point uses more with a larger total GDP | `TINationState.get_ControlPointMaintenanceCost` 0x144940: (GDP / constant)^0.6 / (2 x number of points) x scenario factor. GDP is in dollars, as `gdp` in the snapshot. The constant is 1e9, or, in a scenario with `scaleCPMaintenanceWithStartingGDP` (all five of `TIStartTimeTemplate.json`), the world GDP at the start x 6.26e-6: about 0.99e9 for the 2026 scenario. The scenario factor is `CPMaintenanceModifier`, which none of the five sets. Example: 1000^0.6 = 63.1, / (2 x 4) = 7.9; constructor `controlPointCostScaling` 0.6, `controlPointMaintenanceDivisor` 2 |
| Influence cost above capacity | `GetAnnualControlPointMaintenanceCost` 0x10e40c; subtracted in `GetYearlyIncomeFromNations` 0x10e71c |
| Easier Purge and Crackdown above capacity | `GetOneDayControlPointCapMissionPenalty` 0x10e384 (excess / 3), averaged over the last 32 days in `Daily0000FactionUpdate` 0x10d474; `TIMissionModifier_InsufficientCPMaintenance_Defender.GetModifier` 0x23140 |

## Priorities

Costs are the `priority_*` values in `TIGlobalConfig.json`, read by
`TIGlobalConfig.GetRequiredInvestmentPoints` 0x3319c. Found Military
(`priority_FMI`) and Exofighter (`priority_STO`) are only in the constructor. A
campaign setting can divide all of them. `TINationState.ProcessPrioritySpending`
0x14687c pays for and triggers each completion, and keeps the remainder.
`UI.Codex.codex_priorities1` and `2` describe weights and filling.

| Priority | Key and cost | Effect in `TINationState` |
|---|---|---|
| Economy | ECO 1 | `OnEconomyPriorityComplete` 0x146b28 |
| Welfare | WEL 1 | `OnWelfarePriorityComplete` 0x146c68 |
| Environment | ENV 1 | `OnEnvironmentPriorityComplete` 0x146e80 |
| Knowledge | KNO 1 | `OnKnowledgePriorityComplete` 0x146fa0, `get_knowledgePriorityCohesionChange` 0x146ee0 |
| Government | DEM 1 | `OnGovernmentPriorityComplete` 0x146fe8 |
| Unity | UNI 2 | `OnUnityPriorityComplete` 0x1470d0 |
| Oppression | OPP 1 | `OnOppressionPriorityComplete` 0x147267, `get_OppressionPriorityUnrestChange` 0x1471ef, `get_OppressionPriorityCohesionChange` 0x147234; needs a military: `ValidPriority` 0x145bb8 |
| Spoils | SPO 1 | `OnSpoilsPriorityComplete` 0x147350 |
| Military | MIL 1 | `OnMilitaryPriorityComplete` 0x1471e1 |
| Found Military | FMI 40 | `OnFoundMilitaryPriorityComplete` 0x1486c4 |
| Army, Navy | ARM 60, NAV 100 | `OnBuildArmyPriorityComplete` 0x147fac, `OnBuildSealiftPriorityComplete` 0x148210; upkeep in `SetBaseInvestmentPoints_month` 0x145808 |
| Funding | DEV 1 | `OnFundingPriorityComplete` 0x14753e, clamped to `get_maxFunding_year` 0x14750d |
| Found Space Program | FLI 50 | `OnSpaceFlightProgramPriorityComplete` 0x147b11 |
| Boost | BOO 2 | `OnBoostPriorityComplete` 0x1476c8, `BoostIncrease` 0x1475fd |
| Mission Control | MC 25 | `OnMissionControlPriorityComplete` 0x1479b4, limit `TIRegionState.get_maxMissionControl` 0x15b8ed |
| Nuclear weapons | NUC 80, NUK 40 | `OnInitiateNuclearProgramComplete` 0x148244, `OnBuildNuclearWeaponsPriorityComplete` 0x148345 |
| Exofighter | STO 10 | `OnBuildSTOSquadronPriorityComplete` 0x1488b0 |
| Space Defenses | DEF 50, times 0.5 to 2 | `GetRequiredInvestmentPointsForPriority` 0x145b30 |

## Resources

| Statement | Source |
|---|---|
| Only Money goes below zero | `TIResourcesCost..cctor`, `resourcesAllowedToGoNegative`; floor in `TIFactionState.AddToCurrentResource` 0x10dba8 |
| Research is not stored | `AddToCurrentResource` 0x10dba8. `UI.GeneralControls.ResearchDetail` |
| Uses of each resource | `UI.GeneralControls.InfluenceDetail`, `OpsDetail`, `BoostDetail`, `WaterDetail`, `VolatilesDetail`, `BaseMetalsDetail`, `NobleMetalsDetail`, `FissilesDetail` |
| Which missions cost Money or Boost | `cost.resourceType` in `TIMissionTemplate.json` (`Propaganda`, `HostileTakeover`, `Orbit`) |
| Boost covers a shortfall | `DailySpaceResourceShortage` 0x10f8bc, taken from Boost in `GetYearlyIncomeFromHabs` 0x10eab0 |
| Habs easier to take without Boost | `DailyHabBoostShortage` 0x10f93e in `TIHabState.ModifiedDefenseCombatValue` 0x1a08f0; `TIMissionModifier_SpaceSupportShortage.GetModifier` 0x22100 |
| What uses mission control | `GetMissionControlUsage` 0x10fd50, `GetMissionControlRequirementFromMineNetwork` 0x10fa94; negative `missionControl` in `TIHabModuleTemplate.json`: 13 of 156 module types, 8 of them cores |
| Habs easier to take above the limit | `get_MissionControlShortage` 0x1100a1 in `ModifiedDefenseCombatValue` 0x1a08f0; `TIMissionModifier_DefenderMissionControlShortage.GetModifier` 0x221aa |
| Mishaps above the limit | `UI.GeneralControls.MissionControlDetail`; `TIFactionCondition_iHabSupportFailureLevel.PassesCondition` 0x112dc counts the shortage and is a condition of random events |
| Founding a hab needs free mission control | `FoundPlatformFromFleetOperation.ActorCanPerformOperation` 0x3fbe4, `FoundOutpostFromFleetOperation.ActorCanPerformOperation` 0x40240, `FoundHabOperation.ActorCanPerformOperation` 0x4750c; core modules in `TIHabModuleTemplate.json` need 1 or more |
| Free capacity earns Money and Research | `GetYearlyIncomeFromExcessMissionControl` 0x10f038; constructor 0.2 Money and 0.075 Research a day each |

## Research

| Statement | Source |
|---|---|
| Three global slots, all factions contribute and benefit | `TIFactionState.DistributeResearchToSlots` 0x11579c, `TIGlobalResearchState.OnTechFinished` 0x167e4c |
| A replaced project keeps its progress; what opens the second and third slot | `TIFactionState.SetProjectInSlot` 0x114898, `ProjectAllowedInSlot` 0x114cc1 |
| The largest contributor picks the next tech | `TIGlobalResearchState.Leader` 0x167c2c, `OnTechFinished` 0x167e4c |
| Projects unlock by chance, later | `RollToAddProjectTrigger` 0x11636c, `GetProjectUnlockChance` 0x116284. `UI.Codex.codex_projects0` and `1`. Some projects are certain for a faction, and a campaign option makes them all certain |
| Share and Science raise the chance | `TechContributionBonus` 0x113b60 (average share), times 100 in `RollToAddProjectTrigger` 0x11636c; council Science / 5 in `GetProjectUnlockChance` 0x116284 |
| Project Review grants a failed project | `AddMissedProjectToList`, `CheckForMissedProjectProject` 0x1164bc; `Project_ReviewFailedProjects` (repeatable) in `TIProjectTemplate.json`; `TIEffectsState.ProcessInstantEffect` adds a random missed project without a new roll |

## Space and threat

| Statement | Source |
|---|---|
| Tiers and room for modules | `TIHabState.maxModules` 0x199c82 returns 5, 13, 21 with the core. `UI.Codex.codex_habitats2` |
| Fleet delta-v is the lowest of its ships | `TISpaceFleetState.get_currentDeltaV_kps` 0x1b4322. `UI.Codex.codex_propellant3` |
| About 20 km/s for travel between planets | `UI.Codex.codex_propellant5` (text only) |
| Refill at supply depots and shipyards | `UI.Codex.codex_propellant4` (text only) |
| Threat lights are an estimate | `UI.Intel.AlienThreatTip`; `GeneralControlsController.RefreshAlienThreatPanel` 0x2228ff |

## Text and code disagree

- Order inside a group. `UI.Codex.codex_missions1` says that the higher chance goes
  first between councilors on the same mission. `get_getResolutionOrder` 0x12e980
  compares all missions with the same `resolutionOrder`.
- Limit of Funding. `UI.Nation.FundingPriorityGeneric` says 4% of GDP.
  `get_maxFunding_year` 0x14750d gives 0.5%. The primer says only that there is a
  limit.
- `priority_NUK` is 25 in the constructor and 40 in `TIGlobalConfig.json`. The file
  wins, so the primer says 40.
- `missionDifficultyModifier` in `TIGlobalConfig.json` has no reader in the code. The
  campaign difficulty acts through `AI_GlobalMissionDifficultyModifier_*`.

## The short primer

`primer-short.md` repeats statements from `primer.md`. Its items map to the
sections above: 1 to 3 to "Mission odds", 4 to 6 to "Control points", 7 and 8 to
"Nations", 9 to "Resources", 10 to "Research", 11 to "Space and threat".
