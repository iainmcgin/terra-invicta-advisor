# What each game screen shows the player

> **Spoilers:** this file names things from late in Terra Invicta.

This file decides which fields the advisor may export and when. Every verdict
comes from disassembling the game method named in its row with `tools/il.py`.
Unless a row or note says otherwise, nothing here was checked by running the game.

The sections that name a game version were read in that version. For the others the version was not
written down. What was checked for all of them in version 1.0.65 is that each game member the mod uses
is there (`tools/check_game_names.py`), which fields it can write and whether it can draw a random
number (`tools/writes.py`).

`player` is `GameControl.control.activePlayer`. In the "Screen method" column,
`/` separates the methods that take part in showing the value.

Verdicts:

- `show`: export it for every record that is in the file. The record itself may
  need a condition, given in "Which records to include".
- `gate: <condition>`: export it when the condition is true. Otherwise write
  `null` and put the field's name in `unknown`.
- `omit`: do not export it.

No field is marked `omit`. Two need more than a yes or no: `alien.threat_lights` is a count of
0 to 5 lights, not the hate number, and `nations[].military_tech` is `null` for a nation without
a military.

## Intel levels

`player.GetIntel(x)` is the current level. `player.GetHighestIntel(x)` is the
highest ever reached. The thresholds are set in the `TIGlobalConfig`
constructor. Call the named method, or read the config field, instead of copying
the number.

| Method or config field | Level |
|---|---|
| `HasIntelOnCouncilorLocation` (`intelToSeeNeutralPawn`) | 0.1 |
| `HasIntelOnCouncilorBasicData` | 0.25 |
| `HasIntelOnCouncilorDetails` | 0.5 |
| `HasIntelOnCouncilorMission` | 0.75 |
| `HasIntelOnCouncilorSecrets` | 1.0 |
| `HasIntelOnSpaceAssetLocation` | 0.1 |
| `intelToSeeFactionResources` | 0.25 |
| `intelToSeeFactionObjectives` | 0.5 |
| `intelToSeeFactionProjects` | 0.75 |
| `intelToSeeFactionUnassignedOrgs` | 0.25 |

`FactionView` and `CouncilorView` return an empty list, `false`, `-1` or the word
"Unknown" when a value is hidden. **An empty result from a view does not mean the
real value is empty.** Test the condition yourself first, then read the value.

## Which records to include

| Record | Include when | Screen method |
|---|---|---|
| `factions[]` | always | `FleetsScreenController.PopulatePermanentDropdowns` lists `GameStateManager.AllFactions()` by name, aliens included |
| `nations[]` | `nation.extant` | `NationsScreenController.SetNationListModelData` |
| `councilors[]` | the councilor is the player's, or `HasIntelOnCouncilorLocation(c)` and `player.GetViewofCouncilor(c).location != null` | `NationInfoController.UpdateCouncilorList` (from intel 0.1) / `SpaceObjectDetailController.UpdateNaturalSpaceBodyCanvasTransientData` (`CurrentKnownCouncilors`) |
| `habs[]` | `hab.VisibleToFaction(player)`, which is what `player.KnownHabs` returns | `HabitatsScreenController.SetHabModelData` |
| `fleets[]` | `fleet.VisibleToFaction(player)`, which is what `player.KnownFleets` returns, and `ships.Count > 0` | `FleetsScreenController.UpdateFleetsList` / `SpaceObjectDetailController.UpdateEnemyFleetObjectCanvas` |
| `space_bodies[]` | `body.habSites.Length > 0`, or it has `launches` | `IntelScreenController.Show` lists `GameStateManager.AllSpaceBodies()` except stars, with no other condition |
| `orgs[]` | the org is in `player.availableOrgs`, in `player.unassignedOrgs`, or in `councilor.orgs` of one of the player's councilors | `CouncilGridController.UpdateOrgGrids` |
| `alien.known_sites[]` | `entity.VisibleToFaction(player)` | `IntelScreenController.RefreshAlienTab` |

For councilors, walk each faction's own councilor list and keep those that are
active or detained, as `TIFactionState.CurrentKnownCouncilors` does. Do not iterate
every `TICouncilorState`: that includes recruitment candidates.

`IntelFactionGridItemController.RefreshCouncilors` lists all of a faction's
councilors and labels the hidden ones "Unknown", so a player can count them. The
export leaves them out and does not give the count.

## Snapshot root

These describe the session or the exporter. None is information about another
faction.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `format_version` | none, constant 1 | none needed | none | `show` |
| `mod_version` | none, from the mod | none needed | none | `show` |
| `game_version` | `UnityEngine.Application.version` | `StartMenuController.Initialize` | none | `show` |
| `session` | none, made by the mod | none needed | none | `show` |
| `session_start_date` | `TITimeState.currentDateTime` in the first frame in which `GameControl.loadcycle100` is true after it was false; left out if the mod did not see that | `GeneralControlsController.Refresh` shows the current date | none | `show` |
| `campaign_id` | a hash of `TIGlobalValuesState.realWorldCampaignStart`, the moment on the player's own clock when the campaign was made | no screen shows it, so only the hash is written | none | `show`: the hash only tells two campaigns apart |
| `pass_start_date`, `game_date` | `TITimeState.Now()` | `GeneralControlsController.Refresh` shows the current date | none | `show` |
| `player_faction` | `player.ID`, `player.displayNameCapitalized` | `FleetsScreenController.PopulatePermanentDropdowns` | none | `show` |
| `mission_phase_active` | `TIMissionPhaseState.InMissionPhase()` | `GeneralControlsController.SetSpeedTooltipTrigger` / `CouncilorMissionCanvasController.SetMyCouncilorPanel` | none | `show` |
| `federations` | see `federations[]` | see there | none; left out if it could not be read | `show` |
| `player_objectives` | see `player_objectives[]` | see there | none; left out if it could not be read | `show` |
| `notes`, `errors` | none, written by the mod | none needed | must not name or count a hidden thing | `show` |

## `factions[]`

The panel is `IntelFactionGridItemController`. `IntelScreenController.UpdateActivePlayerUIElements`
makes one for each faction in `AllHumanFactions()` other than the player. **The
alien faction never gets one**, but `FactionView` does not check for that. So
every gate in this table also needs `!faction.IsAlienFaction`. Put `faction == player ||`
in front of every gate except that of `treaties`, which is left out for the player. The player
always sees their own values, but `GetIntel(player)` reaches the needed level only as a side effect.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `id` | `TIGameState.ID` | none needed, identifies a shown record | none | `show` |
| `name` | `displayNameCapitalized` | `FleetsScreenController.PopulatePermanentDropdowns` / `IntelFactionGridItemController.Initialize` | none | `show` |
| `is_player` | `isActivePlayer` | the same methods | none | `show` |
| `is_alien` | `IsAlienFaction` | `FleetsScreenController.PopulatePermanentDropdowns` | none | `show` |
| `resources` | `GetCurrentResourceAmount(r)` | `IntelFactionGridItemController.RefreshResources` / `FactionView.GetResourceString` / `GeneralControlsController.ResourceReportString` | not alien, and `GetIntel >= intelToSeeFactionResources` | `gate: !IsAlienFaction && player.GetIntel(f) >= intelToSeeFactionResources` |
| `monthly_income` | `GetMonthlyIncome(r, true, true)` | the same methods | same as `resources` | `gate:` as `resources` |
| `mission_control_used` | `missionControlUsage`; while it is stale, the sum that `GetMissionControlUsage` would store | the same methods, resource 7 | same as `resources` | `gate:` as `resources` |
| `mission_control_capacity` | `GetMonthlyIncome(MissionControl, true, true)`; while it is stale, `GetMaxMissionControl()` | the same methods, resource 7 | same as `resources` | `gate:` as `resources` |
| `control_point_capacity` | `GetControlPointMaintenanceFreebieCap()` | `GeneralControlsController.ControlPointMaintenanceString` (top bar, second number) / `NationsScreenController.UpdateCPBreakdown` | the player's own | `gate: f == player` |
| `control_point_use` | `GetBaselineControlPointMaintenanceCost(false)` | the same methods, first number | the player's own | `gate: f == player` |
| `current_projects` | `currentProjectProgress` where `accumulatedResearch > 0` | `IntelFactionGridItemController.RefreshProjects` / `FactionView.get_currentProjectProgress` | not alien, and highest intel ever | `gate: !IsAlienFaction && player.GetHighestIntel(f) >= intelToSeeFactionProjects` |
| `completed_projects` | `completedProjectsDistinct` | `IntelFactionGridItemController.RefreshProjects` / `FactionView.get_completedProjectsDistinct` | same as `current_projects` | `gate:` as `current_projects` |
| `objectives` | `FactionView.GetObjectives(Campaign, Unlocked)` | `IntelFactionGridItemController.RefreshObjectives` | not alien, and `GetIntel >= intelToSeeFactionObjectives` | `gate: !IsAlienFaction && player.GetIntel(f) >= intelToSeeFactionObjectives` |
| `treaties` | `HasTruce(player, false)`, else `HasNAP(player, false)`; the player's own `intelSharingFactions` | `IntelFactionRelationsGridItemController.SetListItem` / `IntelFactionGridItemController.Refresh` | not alien, not defeated: those have no panel | `gate: !IsAlienFaction && !defeated`; left out for the player |
| `pool_orgs` | see "Orgs of other factions" | see there | see there | `gate` |
| `unknown` | none, written by the mod | none needed | none | `show` |

- **`treaties`** has no intel check on the screen, and the player is a party to each. A truce hides a pact there, and
  here too. Treaties between two other factions are not exported.
- **`resources`** holds the resources the panel shows as a stock: Money,
  Influence, Operations, Boost, Water, Volatiles, Metals, NobleMetals and
  Fissiles. The panel shows Antimatter only when
  `TIEffectsState.CheckForAnyEffectInContext(Context.CanAmassAntimatter, faction)` is true, and
  Exotics only when the same is true for `Context.CanAmassExotics`. Otherwise leave the key out and put
  `resources.Antimatter` or `resources.Exotics` in `unknown`. Never add
  Research, Projects or MissionControl: the panel does not show them as stocks.
- **`resources` of another faction** are rounded as `ResourceReportString` shows them:
  from 1000 up to 1 decimal of a thousand, million and so on, below that cut to 1
  decimal. Antimatter below 1000 keeps the digits of `TIUtilities.DecimalPlaces`.
  The player's own stay exact.
- **`completed_projects`** are sorted by name. The game keeps them in the order of
  completion, which the panel does not say.
- **`monthly_income`** has the same keys under the same conditions, plus Research. A stale income is
  left out and goes into `unknown`. If it is the player's own, `errors` also says once that some
  incomes were not ready. A Research income of 0 counts as stale for every faction.
- **The player's own values** are read from `TIFactionState`. `FactionView` can return an
  empty list for the player.
- **`monthly_income` of another faction** is the cached value only, rounded as the panel shows it
  (`FactionView.GetResourceString`, below 1000 with the digits of `TIUtilities.FormatSmallNumber`). A
  switch on the panel turns it into a daily amount. A stale income goes into `unknown`: working it out
  reaches `GetMissionControlUsage`, which stores and can raise an event. `Daily0000FactionUpdate` works
  out every income of every faction, so in play they are ready, and after a load they are missing until
  the next day. No error is reported for that. The panel multiplies Research by the bonus of the
  faction's distribution over the categories, and the export does not.
- **`mission_control_capacity`** is the capacity, the second number in the
  panel's "used / capacity". It is not the amount left over.
- **`control_point_capacity`, `control_point_use`**: the top bar rounds both to a whole number,
  and its tooltip shows the use to 1 decimal. The argument `false` leaves out points with
  `benefits_disabled`. `IntelFactionGridItemController.RefreshResources` also sets the text for
  other factions. Whether that row can be hidden was not traced, so theirs are not exported and
  are listed in `unknown`.
- **`objectives`**: when the list is empty, the panel shows the faction's victory
  objective with no intel check. Do not export that.
- A defeated faction's panel is hidden. Its values are stale, so treat its gated
  fields as unknown when `faction.defeated`.

## `nations[]`

`NationInfoController.UpdatePrimaryDisplayElements` shows these for any existing
nation, with no intel check.

| Field | Game member (`TINationState`) | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `id`, `name` | `ID`, `displayName` | `NationInfoController.UpdatePrimaryDisplayElements` | none | `show` |
| `gdp` | `GDP` | same | none | `show` |
| `per_capita_gdp` | `perCapitaGDP` | same | none | `show` |
| `population` | `population` | same (shows `population_Millions`) | none | `show` |
| `democracy`, `education`, `inequality`, `cohesion`, `unrest` | the properties of the same names | same | none | `show` |
| `unrest_rest_value`, `unrest_change_month` | `unrestRestState`, `GetMonthlyUnrestMovement()` | `NationInfoController.BuildUnrestTooltip` / `RestStateString` (`UI.Nation.MovingToRestState`), in the nation panel and the nations screen | none; rounded as `TIUtilities.FormatSmallNumber` does | `show` |
| `sustainability` | `SustainabilityValueForDisplay(sustainability)` | same | none | `show` |
| `military_tech` | `militaryTechLevel` | same / `GetMilitaryDescriptiveStringAndValue` | only a nation with a military | `show`; `null` without `unknown` when `nation.military` is false, because that means none, not hidden |
| `control_point_cost` | `ControlPointMaintenanceCost` | `NationInfoController.ControlPointTooltip` (`UI.Nations.CPMaint7`) / `NationsScreenController.UpdateCPBreakdown` | none; the tooltip leaves out a 0 | `show` |
| `nuclear_weapons` | `numNuclearWeapons` | `NationInfoController.UpdatePrimaryDisplayElements` | none | `show` |
| `armies` | `numStandardArmies` | same | none | `show` |
| `research_month` | `research_month` | same | none, but see "Reads that write" | `show` |
| `investment_points_month` | `BaseInvestmentPoints_month()`, the overload without arguments | same (`investmentNationValue`) / `BuildInvestmentTooltip` | none; shown to 2 decimals | `show` |
| `direct_investment_limit`, `direct_investment_left` | `MaxAnnualDirectInvestIPs`, `MaxDirectInvestIPsRemainingThisYear()` | `NationInfoController.UpdateDirectInvestSummaryData`, as used / limit | none | `show` |
| `direct_investment[].priority` | each of `Enums.PriorityTypes` where `EverAllowedForDirectInvest(p)` and `ValidPriority(p)` | `NationInfoController.UpdateDirectInvestList` | the player holds a control point in the nation: the mod's own limit, to keep the file short. The screen has none | `gate: nation.controlPoints.Any(p => p.faction == player)` |
| `direct_investment[].cost` | `InvestmentPointDirectPurchasePrice(p, player)` | `DirectInvestPriorityListItem.UpdateDIData` (column "Per IP Cost") | the same; rounded as `TIUtilities.FormatBigOrSmallNumber` does | `gate:` as `priority` |
| `direct_investment[].can_buy` | `CanDirectInvest(player, p, out most)`: `most`, or 0 when it is false | `DirectInvestPriorityListItem.UpdateDIButtonsInteractable`. The button also asks whether the player can pay, which is not in this number | the same | `gate:` as `priority` |
| `boost_month` | `currentBoost_month` | same | none | `show` |
| `funding_month` | `spaceFunding_month` | same | none | `show` |
| `federation` | `federation`: `ID`, `displayName` | `NationInfoController.BuildSpecialRelationshipTooltip` | `inFederation`; otherwise left out | `show` |
| `boost_month_shared`, `funding_month_shared` | `boostIncome_month_dekatons`, `spaceFundingIncome_month` | `NationInfoController.UpdatePrimaryDisplayElements`, which shows them beside the nation's own numbers | `inFederation`; otherwise left out | `show` |
| `can_leave_federation` | `CanLeaveFederation()`, all that `LeaveFederationOption.Allowed` asks of a nation that exists | first line of the text below | in a federation, and the player holds the executive control point; otherwise left out | `show`, and narrower than the screen |
| `leave_federation_blocked_by` | the lines of `CanLeaveFederationFeedback()` that end in the game's word for "fail" (`ScreenValues.FailedConditions`) | `AlliesGridItemController.AllyTooltip`, `NationRelationsListItemController.AllyButtonTip` | as `can_leave_federation` | `show`, and narrower than the screen |
| `funding_limit_month` | `maxFunding_year` / 12 | `NationInfoController.BuildSpaceFundingTooltip` | none | `show` |
| `space_program` | `ValidPriority(LaunchFacilities)`: a program of the nation or of its federation | `NationInfoController.UpdatePriorityList` has the Boost row only then | the list of priorities could be read | `show` |
| `boost_per_completion`, `boost_per_completion_low` | `BoostGainHigh()`, `BoostGainLow()`, both / 12 | `NationInfoController.PrioritySummaryString`, in the Boost row, per year | `space_program`; otherwise left out. The low value is also left out when it equals the high one | `gate`, without `unknown` |
| `priority_progress` | `GetAccumulatedInvestmentPoints(priority)`, to 2 decimals as on screen | `PriorityListItemController.priorityAccumulationStr` | the rows of `UpdatePriorityList`, for every nation. Points gathered for a priority that is not open now have no row and are left out, and so is a priority with 0 points | `show` |
| `regions` | `regions`: `templateName` | `NationInfoController.UpdateRegionList`, `RegionController.RegionTooltip` | none: neither asks for intel | `show` |
| `navies`, `navies_max` | `numNavies`, `maxNavies` | `NationInfoController.BuildNavalTooltip` | none | `show` |
| `mission_control` | `currentMissionControl` | same | none | `show` |
| `executive_faction` | `executiveFaction` | same | none | `show` |
| `control_points[].faction` | `TIControlPoint.faction` | `NationInfoController.ControlPointTooltip` | none; `null` means unowned | `show` |
| `control_points[].type` | `controlPointType` | `NationInfoController.ControlPointTooltip` | none | `show` |
| `control_points[].executive`, `.defended`, `.benefits_disabled` | `executive`, `defended`, `benefitsDisabled` | `ControlPointGridItemController.SetGridItem` | none | `show` |
| `control_points[].disabled_until` | `crackdownExpiration` | `NationInfoController.ControlPointTooltip`, for any owned point of any nation. The calendar (`CalendarDayGridItemController.GetMonthlyEvents`) shows it for the player's own points only | `benefitsDisabled` and owned | `show`; left out when there is none |
| `control_points[].defended_until` | `defendExpiration` | same | `defended` and owned | `show`; left out when there is none |
| `control_points[].priorities` | `GetControlPointPriority(p, false)` for each of `Enums.PriorityTypes` where `ValidPriority(p)` | `NationInfoController.UpdatePriorityList` / `PriorityListItemController.SetListItem` | none: the list shows the weights of every control point, whoever holds it. Only its buttons need an own control point | `show` |
| `public_opinion` | `GetPublicOpinionOfFaction(ideology)` for each of `GameStateManager.ActiveHumanIdeologies()`. The entry for `FactionIdeology.Undecided` has the key `Undecided` | `NationInfoController.BuildPublicOpinionTooltip` / `BuildPublicOpinionLine` | none; rounded to a whole percent, as shown | `show` |
| `wars` | `wars` | `NationInfoController.UpdateWarGrid` | none; existing nations only | `show` |
| `allies` | `allies` | `NationInfoController.UpdateAllyGrid` | none; existing nations only | `show` |
| `rivals` | `rivals` | `NationInfoController.UpdateRivalryGrid` | none; existing nations only | `show` |
| `unknown` | none, written by the mod | none needed | none | `show` |

- **`sustainability`**: the screen does not show the raw value. The display value
  runs the other way, so a higher number is better. Export the display value.
- **`executive_faction`** and **`control_points[].faction`**: `null` means nobody
  holds it. It is not hidden, so do not list it in `unknown`. For a nation without control
  points the game's getter throws, so do not ask it.
- **`control_points[].priorities`**: the screen hides the row of a priority that
  `ValidPriority` refuses, such as Build Army in a nation without a military. The game can
  still store a weight for it, so leave that out. The keys are the names on the screen:
  `LaunchFacilities` is "Boost". A weight of 0 is left out to keep the file short.
- **A coast** is not a field: no screen says it in words. `navies_max` is 0 without one.
- **The first Boost of a new space program** (`spaceflightInitialBoost`) is on screen, per year: `NationInfoController.PrioritySummaryString`
  shows it in the row of the priority that starts one (`Civilian_InitiateSpaceflightProgram`). It is not exported, because
  it is the same for every nation.

## `federations[]`

Made from the `federation` of each nation that exists. All of it is in
`NationInfoController.BuildSpecialRelationshipTooltip`, which every player can open for every nation.

| Field | Game member | Condition | Verdict |
|---|---|---|---|
| `id`, `name` | `ID`, `displayName` | none | `show` |
| `members` | `members` that exist | none | `show` |
| `leader` | `leadNation` | none | `show` |
| `leader_can_veto` | `hegemonicFederation`: the leader's democracy is below `fedLeaderDemocracyScoreToLeaveFederationFreely` | none | `show` |

## `councilors[]`

Get the view with `player.GetViewofCouncilor(councilor)`, and test the condition before each
read. The enemy panel is `CouncilorMissionCanvasController.UpdateEnemyCouncilorPanel`.
The player's own is `CouncilorMissionCanvasController.UpdateMyCouncilorPanel`.

| Field | `CouncilorView` member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `id` | `councilor.ID` | none needed, identifies a shown record | own, or basic data; otherwise a temporary number | `gate: own \|\| HasIntelOnCouncilorBasicData` |
| `name` | `displayNameCurrent` | `UpdateEnemyCouncilorPanel` / `CouncilorsListItemController.UpdateListItem` | basic data; otherwise "Unknown" | `gate: HasIntelOnCouncilorBasicData` |
| `is_mine` | `councilor.faction == player` | `UpdateMyCouncilorPanel` | none; `false` says nothing about whose it is | `show` |
| `faction` | `factionCurrent` | `UpdateEnemyCouncilorPanel` / `SpaceDetailCouncilorsListItemController.SetListItem` | basic data | `gate: HasIntelOnCouncilorBasicData` |
| `job` | `councilorJobStringCurrent` | `UpdateEnemyCouncilorPanel` / `IntelCouncilorListItem.UpdateListItem` | basic data | `gate: HasIntelOnCouncilorBasicData` |
| `location` | `location` | `SpaceDetailCouncilorsListItemController.SetListItem` / `CouncilorMissionCanvasController.FillOutTargetDropdown` | own, or location | `gate: own \|\| HasIntelOnCouncilorLocation` |
| `attributes` | `GetAttribute(a)` | `UpdateEnemyCouncilorPanel` | basic data and details | `gate: HasIntelOnCouncilorBasicData && HasIntelOnCouncilorDetails` |
| `traits` | `traits` | `UpdateEnemyCouncilorPanel` / `TICouncilorState.VisibleSummary` | all with details; only `easilyVisible` ones with basic data | `gate: HasIntelOnCouncilorBasicData`, see the note on `traits` |
| `orgs` | `orgs` | `UpdateEnemyCouncilorPanel` | basic data and details | `gate:` as `attributes` |
| `missions` | `GetMissionsList(councilor)` | `UpdateEnemyCouncilorPanel` | basic data and details | `gate:` as `attributes` |
| `current_mission` | `currentMissionDisplayName` | `UpdateEnemyCouncilorPanel` / `SpaceDetailCouncilorsListItemController.SetListItem` | mission; for others, not in the mission phase | `gate: HasIntelOnCouncilorMission && (own \|\| !InMissionPhase())` |
| `mission_target` | `currentMissionTargetDisplayName` | `UpdateEnemyCouncilorPanel` | same as `current_mission`; see the note on it | `gate:` as `current_mission` |
| `xp` | `councilor.XP` | `CouncilGridController.SetCouncilorXPText`, `CouncilorGridItemController` | own | `gate: own` |
| `augmentations` | `councilor.GetCandidateAugmentations()` and the getters of each `CouncilorAugmentationOption`; `affordable` is `CouncilorCanAfford` | `CouncilGridController.SetAugmentationPanel`, `CouncilorAugmentationListItemController.UpdateListItem` | own. The list itself has only what the panel shows | `gate: own` |
| `turned` | `turned` | `UpdateEnemyCouncilorPanel` / `UpdateMyCouncilorPanel` / `CouncilorGridItemController.UpdateListItem` | secrets, or the councilor is the player's agent | `gate: view.turned \|\| HasIntelOnCouncilorSecrets` |
| `unknown` | none, written by the mod | none needed | none | `show` |

- **`id`**: the real ID of an "Unknown" councilor is a leak. After intel decays, an
  older file gives the name for it, and the game makes the IDs of a faction's
  councilors one after another. Without basic data, or when that check fails, write a
  temporary number: from -1 down in the snapshot, from -1001 down in the odds. They
  are given afresh in every file, in an order that comes neither from the ID nor
  from the game's list.
- **Order**: the game's list goes faction by faction, so a place in it gives the
  faction away. Unidentified councilors go last, by location name, and in random
  order within one location. Errors about them go last too, and name nobody. In
  the odds, unidentified targets go after the others of the same mission.
- **`name`** is not nullable in the schema. Without basic data write "Unknown", as
  the screen does, and put `name` in `unknown`.
- **`augmentations`**: `GetCandidateAugmentations` makes the list anew on every call, from
  the attributes below their maximum and the traits that the councilor can get or lose. It
  works without a random draw. So opening the panel fixes nothing that an export could reveal early.
  **Never call `TICouncilorState.ApplyAugmentation`:** it buys the row. The assembly rules
  forbid it.
- **What a trait does** is not exported. `lookup_template` reads it from the game's files,
  only for a trait that is in `traits` or `augmentations`, and shows the parts of
  `TITraitTemplate.fullTraitSummary`. It leaves out what the panel does not show: the chance
  to get a trait, the trait that it comes from and the project that it needs.
- **`location`**: during the mission phase the view gives another faction's
  councilor its place from before the phase. Use the view, never
  `councilor.location`, or the export reveals where the councilor went.
- **`attributes`, an estimate and a known value.** Without details the view can
  return a guess from the councilor's job, and the screen marks it as unknown.
  Only `HasIntelOnCouncilorDetails` tells them apart, because `GetAttribute` returns either one without
  saying which.
- **`attributes.Loyalty`** returns *apparent* loyalty without secrets. Export it as
  `ApparentLoyalty`. Add `Loyalty` only when `HasIntelOnCouncilorSecrets`, or the
  councilor is yours and `transparentLoyalty` is true. Otherwise put
  `attributes.Loyalty` in `unknown`.
- **`traits`**: with basic data but not details, export the visible traits and put
  `traits` in `unknown`, because there can be more.
- **`missions`**: without details the view can return a guess from the job. Do not
  export it.
- **`current_mission`** is `null` for a councilor with no mission. List it in
  `unknown` only when the gate is false.
- **`mission_target`**: when the target is a councilor for whom `HasMemoryOnCouncilorBasicData` is
  false, the view says "Unknown". Write `null` and put `mission_target` in `unknown`. Do the same for
  a fleet that the player has no name for.
- **`turned`**: `view.turned` is `false` both when the councilor is loyal and when
  the player cannot tell. Write `true` when `view.turned`, `false` when it is
  false and `HasIntelOnCouncilorSecrets`, and otherwise `null` with `turned` in
  `unknown`. This applies to your own councilors too: they start below the
  secrets level. Never read `councilor.turned` or `councilor.agentForFaction`.

## `habs[]`

Once a hab is in the list, no screen applies a further intel check to these.

| Field | Game member (`TIHabState`) | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `id`, `name` | `ID`, `displayName` | `SpaceObjectDetailController.UpdateHabCanvas` | none | `show` |
| `faction` | `faction` | `SpaceObjectDetailController.UpdateHabCanvas` | none | `show` |
| `type` | `habType` | `SpaceObjectDetailController.UpdateHabCanvas` (`description`) | none | `show` |
| `tier` | `tier` | `HabitatsScreenController.UpdateHabPreviewDisplay` | none | `show` |
| `location` | `LocationName` | `HabitatsScreenController.UpdateHabPreviewDisplay` | none | `show` |
| `modules` | `AllModules()`, each `moduleTemplate.displayName` | `SpaceObjectDetailController.UpdateHabSectorsList` / `SectorsListItemController.UpdateListItem` | none | `show` |
| `under_construction[].module` | `AllModules()` where `underConstruction` | the same methods show an icon, alien habs included | none | `show` |
| `under_construction[].completion` | `completionDate` | `HabGridCell.SetTooltip` / `TIHabModuleState.FullSummary`, for any owner except the aliens | none | `show`; `null` when `module.IsAlien()`, or when `module.decommissioning`, because the tooltip then shows another date |
| `unknown` | none, written by the mod | none needed | none | `show` |

## `fleets[]`

| Field | Game member (`TISpaceFleetState`) | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `id` | `ID` | none needed, identifies a shown record | none | `show` |
| `name` | `GetDisplayName(player)` | `SpaceObjectDetailController.UpdateEnemyFleetObjectCanvas` | none, but see "Reads that write" | `show` |
| `faction` | `faction` | `SpaceObjectDetailController.UpdateEnemyFleetObjectCanvas` | none | `show` |
| `location` | `dockedLocation`, or `orbitState.displayName` | `UpdateEnemyFleetObjectCanvas` / `TISpaceFleetState.GetLocationDescription` | none; `null` in transit | `show` |
| `destination` | `trajectory`, first leg only, as `GetLocationDescription` does | `UpdateEnemyFleetObjectCanvas` / `UpdateEnemyFleetTransferData` / `FleetsSceenFleetListItemController.ShouldShowTransitData` | the transfer has launched, or the fleet is the player's or a permanent ally's | `gate: fleet.faction == player \|\| fleet.faction.permanentAlly(player) \|\| (transferAssigned && trajectory.launched)` |
| `arrival` | `trajectory.finalArrivalTime` | `SpaceObjectDetailController.FleetTransferTwoLiner`, called by `UpdateEnemyFleetObjectCanvas`, `UpdatePlayerFleetObjectCanvas` and `FleetsSceenFleetListItemController.UpdateTransitData` | same as `destination`; aliens have no rule of their own | `gate:` as `destination` |
| `ship_count` | `ships.Count` | `UpdateEnemyFleetObjectCanvas` | none | `show` |
| `ship_classes` | each `ship.template.fullClassName` | `ShipsInFleetListItemController.SetListItem` / `FleetsScreenShipListItemController.UpdateListItem` | none | `show` |
| `delta_v_kps` | `currentDeltaV_kps` | `UpdateEnemyFleetObjectCanvas` | none | `show` |
| `unknown` | none, written by the mod | none needed | none | `show` |

- **`ship_count` and `ship_classes`** have no gate. Do not use
  `TISpaceFleetState.DetailsVisibleToFaction`: no method in the game calls it, and
  the screens list the ships of every known fleet.
- **`destination`**: when the gate is false, write `null` and list `destination` in
  `unknown`, **whether `transferAssigned` is true or false**. The screen does not tell
  the player that another faction has planned a transfer, so the two cases must look
  the same. When the gate is true and there is no transfer, write `null` and leave
  `unknown` alone.
- `destination` is the first of these that is set: `exitsSolarSystem`,
  `destinationFleet`, `destinationStation`, `collisionTarget`, `destinationOrbit`. A fleet or station
  is set when `TIGameState.Valid` holds for it. If there is a transfer and none of the five is set, write
  `null` and put `destination` in `unknown`. "Leaving the solar system" is the mod's wording for
  `exitsSolarSystem`.
- **Do not follow `nextTrajectory`.** The screens' text (`FleetTransferTwoLiner`)
  names the first leg only. The next leg appears as an icon at most, and its station
  icon only when the first leg also goes to a station.
- **`arrival`** is the end of the last leg, because that is the date the screens' text
  gives beside the first leg's destination. The calendar uses the first leg's
  `arrivalTime`, and only for places near the player's own fleets and habs. The date is
  exported without the time of day.
- When the destination is a fleet that the player has no name for (see "Reads that
  write"), write `null` and put `destination` in `unknown`. Do the same for a
  councilor's `location` or `mission_target` that is such a fleet.

## `space_bodies[]`

The bodies tab of the Intel screen lists every body to every player from the start. What
depends on the player's own prospecting is `survey` and the outputs.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `id`, `name`, `orbits` | `ID`, `displayName`, `barycenter.displayName` | `IntelSpaceBodyListItemController.Initialize` (name, icon of what it orbits) | none | `show` |
| `survey` | `player.Prospected(body)`, `FleetSurveyingPlanet(body)`, `ProspectorEnRoute(body)`, in this order | `IntelSpaceBodyListItemController.Refresh` | none: all three are about the player's own intel and fleets | `show` |
| `survey_due` | `player.ProspectorArrival(body)` | `SpaceObjectDetailController.UpdateNaturalSpaceBodyCanvas`, text `UI.Space.ProbeArrival` | a probe is on its way. For a fleet the date is not read: list it in `unknown` | `show` |
| `can_send_probe` | `player.CanProspectWithProbe(body, false)` | `IntelSpaceBodyListItemController.Refresh` shows the button | none | `show` |
| `launches[]` probe | `LaunchProbeOperation.EarthCost(player, body)` | `LaunchProbeOperation.GetDescription`, shown by `OperationCanvasController.SetOperationInfo` | `OpVisibleToActor(player, body)`, which is `can_send_probe` | `show`, whatever the player can pay |
| `launches[].days` for a probe | the same cost's `completionTime_days` | the tooltip of the Intel screen's button, for costs that the player can pay | `cost.CanAfford(player, 1, null, inf)`; otherwise `null`. It depends on the number of taken sites, also those with a base that the player does not know of | `gate`, without `unknown` |
| `launches[]` platform | over `GetPossibleTargets(player, body)`, `CoreModule(false).CostFromEarth(player, target, false)` within `maxHabBoostFromEarthDuration_days`, the one with the least Boost | `FoundHabOperation.GetDescription` ("minimum cost from Earth") | `OpVisibleToActor(player, body)` of `FoundPlatformOperation` | `show`, whatever the player can pay |
| `launches[]` outpost | the same, over the sites that have a `sites[].outpost.cost`, not over `GetPossibleTargets` | same | as `sites[].outpost` | `show`, whatever the player can pay |
| `launches[].to`, `.days` for an outpost, platform | the target's `displayName` and the same cost's `completionTime_days` | the target list, `OperationTargetListItemController.SetListItem`, which opens only if the player can pay and has the mission control (`FoundHabOperation.ActorCanPerformOperation`) | `cost.CanAfford(player, 1, null, inf)`, and the stored mission control capacity less use covers `-core.missionControl`; otherwise, or while either is stale, `null` | `gate`, without `unknown` |
| `sites[].outpost.cost` | `FoundOutpostOperation`'s `CoreModule(false).CostFromEarth(player, site, false)` within `maxHabBoostFromEarthDuration_days` | the target list, as for `launches[].days` | the site is free (`sites[].free`), `Prospected(body)`, `EligibleforColonization(body)`, and an effect in the operation's `GetRequiredConstructionTechEffectContext()`; otherwise left out | `gate`, without `unknown` |
| `sites[].outpost.days` | the same cost's `completionTime_days` | same | as `launches[].days` for an outpost, for this site's cost | `gate`, without `unknown` |
| `mine_boost` | `BoostCostFromEarth(body.irradiatedMultiplier, body, player, body, 1, null)` of the template `OutpostMiningComplex`, to 2 decimals | `IntelSpaceBodyListItemController.SetHabValuesTooltip`, text `UI.Intel.HabValueMineGravity` | none: the tooltip is on every body with sites, also before the player can build a mine. `null` for a body without sites | `show` |
| `sites[].site` | `site.displayName` | `BaseSiteListItemController.SetSiteNameText` | none | `show` |
| `sites[].irradiated` | `site.irradiated` | `BaseSiteListItemController.SetSiteNameText` puts a hazard symbol before the name | none | `show` |
| `sites[].free` | `site.hab == null` | the tab "Prospecting" of the Intel screen with the filter "No Faction Presence", see the note on `free` | `player.Prospected(body)` | `gate` |
| `sites[].monthly_output` | `site.GetMonthlyProduction(resource)` for the five mined resources | `BaseSiteListItemController.SetListItem`, `HabitatsScreenController.SetMineProductivityValues` | `player.Prospected(body)`; otherwise `null`, and the two fields below have values | `gate`, without `unknown` |
| `sites[].lowest_output`, `.highest_output` | `GetHabSiteMinProductivity_month`, `GetHabSiteMaxProductivity_month`, with the digits on screen (`ScreenValues.SiteOutput`) | `BaseSiteListItemController.SetListItem` | not prospected; otherwise `null` | `gate`, without `unknown` |
| `sites[].base`, `.base_owner` | `site.hab`, `site.hab.faction` | `BaseSiteListItemController.SetListItem` | `site.hasPlannedOrOperatingBase && player.HasIntelOnSpaceAssetLocation(site.hab)` | `gate`; otherwise `null`, **not** listed in `unknown` |

- **`free`** has no intel check beside the survey, because the Prospecting tab has none.
  `IntelScreenController.RefreshAll` switches the tab on as soon as one body is surveyed. `SetHabSiteListModelData`
  puts in every site of `ProspectedSpaceBodies()`, the bodies for which `Prospected` holds. With the third entry
  of its faction filter, `UpdateHabSitesListVisibility` leaves only the sites whose `hab` is null. A planned
  base is a `hab` too.
- **A base that the player does not know of** makes `free` false, and nothing more is told. `base` stays null and is
  not in `unknown`. The row of the tab shows also the name and faction of such a base
  (`IntelHabSiteListItemController.Refresh`, without an intel check), but the detail panel of the body hides
  them, so the export follows the stricter screen.
- **A site with the player's own running mine:** `BaseSiteListItemController` shows the
  income of that mine instead. The export keeps the output of a basic mine, which the
  screen showed before the base was founded.
- **An orbit that no launch offers** although it looks free can have a hidden hab. The
  game's own list of targets gives the same away, but that list opens only if the player
  can pay and has the mission control. So the cheapest target has its name and days under the same condition, and the
  other targets are never named.
- **The Money for a mine** is on no screen until the player has a base there: the tooltip of
  a module, `HabModuleListItem.SetTooltipText`, belongs to the hab on the screen. It is not
  exported.
- **`outpost`, and the outpost in `launches`,** use the free sites (`site.hab == null`), as the game's own list of targets
  does (`vacantHabSites`). For them the mod checks the conditions of `OpVisibleToActor` one by one. For the probe and the
  platform it calls `OpVisibleToActor`, and for the platform also `GetPossibleTargets`.

## `orgs[]`

Only the player's own market, pool and councilors, so nothing here depends on intel.
For those of other factions see "Orgs of other factions". Each org is an `OrgItemView`,
and its tooltip is the text of `TIOrgState.description(true, player, false, false)`.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `id`, `name`, `tier` | `TIOrgState.ID`, `.displayName`, `.tier` | `OrgItemView.UpdateOrgItem` | none | `show` |
| `place`, `councilor` | the list it is in | `CouncilGridController.UpdateOrgGrids` | none | `show` |
| `active` | `applyingBonuses` | `TIOrgState.description` | none; `null` for an org without a councilor | `show` |
| `cost` | `GetPurchaseCost(player)` for the market, `GetTransferCost()` for the pool, each with `GetSingleCostValue(resource)` | `OrgItemView.UpdateOrgItem` | none; `null` for an org with a councilor | `show` |
| `monthly_income` | `adjustedIncomeMoney_month`, `...Influence...`, `...Ops...`, `...Boost...`, `...Research...`, `incomeMissionControl`, `projectCapacityGranted` | `TIOrgState.description` | none | `show` |
| `attributes` | `persuasion`, `investigation`, `espionage`, `command`, `administration`, `science`, `security` | same | none | `show` |
| `priority_bonuses` | `economyBonus` and the eleven others. The screen repeats `militaryBonus` for each priority that builds forces, and `spaceflightBonus` for the space program and for launch facilities | same, as "P0" | none | `show` |
| `research_bonuses`, `mining_bonus` | `techBonuses`, `miningBonus` | same, as "P0" | none | `show` |
| `missions`, `project` | `missionsGranted`, `projectGranted` | same | none | `show` |
| `requires_traits`, `prohibits_traits` | `requiredOwnerTraits`, `prohibitedOwnerTraits` | same | none | `show` |
| `requires_nation` | `homeNation`, if `requiresNationInterest` | same | none | `show` |
| `can_take` | for each of the player's councilors `org.CouncilorCanAcquire(c)` and `c.SufficientCapacityForOrg(org)` | `OrgItemView.IsAssignable` dims the others. Its third condition, `CanPurchaseOrg`, is the price, and is left out | none; `null` for an org with a councilor | `show` |

If the section throws, the file has no `orgs`, because half a list would say that the
rest does not exist.

## Orgs of other factions

`other_orgs[]` and `factions[].pool_orgs`. No screen lists all orgs of a faction. All of this is from the disassembly
of 1.0.65, not checked in the running game.

| Where | What it shows | Condition | Verdict |
|---|---|---|---|
| The panel of a councilor, `UpdateEnemyCouncilorPanel` | `CouncilorView.orgs`, each with the tooltip `TIOrgState.description`, so all of an `Org` | as `councilors[].orgs`: basic data and `HasIntelOnCouncilorDetails` | `seen_in` "councilor_panel" |
| The targets of a mission with `TIMissionTarget_Org`, such as Hostile Takeover (`ActivateOrgTargets`, `TargetOrgListItem_Data`) | the orgs of councilors, which the export has from the panel of the councilor, and those in a faction's pool, with the faction's icon and the same tooltip | for a pool that of `FactionView.knownUnassignedOrgsPool`: `GetIntel(faction) >= intelToSeeFactionUnassignedOrgs`, or details on any of its councilors. Not aliens or a `permanentAlly`, and only orgs with `IsEligibleForFaction(player)`. The player has an active councilor on Earth with such a mission, and for the org's home region `ValidDestination` holds for one such councilor | `seen_in` "takeover_targets", for pool orgs only. A councilor's org always has "councilor_panel" |
| The game's search, `CanDisplaySearchableGameStateWithIntel` | nothing: it refuses every org whose `factionOrbit` is another faction | none | nothing to export |
| The Intel panel of a faction, the org market | no org of another faction | none | nothing to export |
| The trade window | what can be traded | `trade.offers`, see "Screen file" | only while it is open |

- **`pool_orgs` in `unknown`** when that condition does not hold. `knownUnassignedOrgsPool` returns an empty list then,
  which would look like "none". An empty `pool_orgs` means that no org there can be taken now.
- **The conditions of the list** are those of Hostile Takeover: `TIMissionCondition_TargetInRange` asks `OnEarth` and
  `ValidDestination`, where a trait can forbid the councilor a nation (`restrictedLocations`). So an org
  can leave the list and still be theirs. A lack of Money or Influence does not close the list: `CanAfford`, which
  `CouncilorMissionButtonController.SetMissionData` asks, tests only a `TIMissionCost_Flat`, and Hostile Takeover has a
  `TIMissionCost_Bonus`.
- **Never half a list.** If one org of a councilor or a pool cannot be read, none of that list is exported, and `orgs` or
  `pool_orgs` is in `unknown`. In `trade.offers` the others stay, and `orgs` is in `unknown` of that side.
- **`cost` and `can_take`** are null: they are about the player's own market and pool.
- No count of orgs is exported, and `GetStealableOrgs` is not asked: only the game's advice uses it.

## `research`

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `techs[].data_name`, `.name` | `TIGlobalResearchState.GetTechProgress(0..2).techTemplate` | `ResearchPanelController.UpdatePanel` | none | `show` |
| `techs[].progress` | `TechProgress.accumulatedResearch` | same | none | `show` |
| `techs[].cost` | `techTemplate.GetResearchCost(player)` | same | none | `show` |
| `techs[].leader` | `TIGlobalResearchState.Leader(slot)` | same | the tech has progress and the leader has contributed; `null` means no leader yet, not hidden | `show` |
| `techs[].contributions` | `TechProgress.factionContributions` | same / `FactionContributionListItemController.UpdateListItem` | none, for every faction; shown as whole numbers | `show` |
| `techs[].my_weight`, `my_projects[].my_weight` | `player.GetResearchPriority(slot)` | `ResearchPanelController.UpdatePanel` (`priority`, the coloured bars) | the player's own | `show` |
| `techs[].my_share`, `my_projects[].my_share` | `player.FractionWeightInSlot(slot, OrgProjectAllowed(), HabProjectAllowed())` | same (`ContributionWeightPercentageText`) | the player's own; shown to a whole percent | `show` |
| `finished_techs` | `TIGlobalResearchState.FinishedTechs()` | `ResearchScreenController.UpdateArchivesPanel` | none | `show` |
| `my_projects[]` in an open slot | `player.currentProjectProgress` with `slot` 3 to 5: `projectTemplate`, `accumulatedResearch`, `completed`, `GetResearchCost(player)` | `ResearchPanelController.UpdatePanel` | the player's own | `show` |
| `my_projects[]` with `paused` | the same with `slot` 6 or more, or in a slot that is closed (`TIFactionState.ProjectPaused`) | `ResearchScreenController.UpdateSelectProjectPanel` / `ProjectsButtonListItemController.UpdateListItem` (`GetProjectProgressValueByTemplate`) | it is among the projects to pick | `gate: player.availableProjects.Contains(project)`, and not `completed`: a finished repeatable one still has its old points; leave it out otherwise |
| `project_slots[]` | `ProjectAllowedInSlot(3..5)`, `NewProjectRequired(slot)`, `GetProjectProgressInSlot(slot)` | `ResearchScreenController.UpdateResearchLists` (closed background and what opens the slot) | the player's own | `show` |
| `available_projects` | `player.availableProjects` | `ResearchScreenController.UpdateSelectProjectPanel` (`SelectableProjects`) | the player's own | `show` |
| `completed_projects` | `player.completedProjectsDistinct` | `ResearchScreenController.UpdateArchivesPanel` | the player's own | `show` |

`available_projects` includes projects already in progress, which the selection panel
leaves out. They are the player's own and also appear in `my_projects`, as the paused ones do.

The panel also shows the points per day of each slot, the date when a tech will be finished and, by a
different background, who is expected to win it. All three ask for `GetDailyIncome` without the
arguments that keep it from refreshing a stale income, the last two for every faction. They are left out.

`visible_projects` lets the server's lookups name the same projects as the tech tree:

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `visible_projects` | each of `TIGlobalResearchState.GetAllProjects()` | `ResearchScreenController.ToggleTechVisibility` (which items) / `UpdateSelectedTechPanel` (name, cost, benefits, requirements, unlocks) | `ShouldHide(player)` is false | `gate: !project.ShouldHide(player)`; leave out otherwise, and never report it in `errors` |

`TIProjectTemplate.ShouldHide` hides a project that is not completed in any of these cases:

- The player's faction cannot have it.
- It, or something before it, needs unfinished alien research.
- An objective or milestone has not been reached.
- The harsh tech tree option is on, and its techs are not finished.

`tools/writes.py` finds only cache writes in it.

## `alien`

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `threat_lights` | `player.GetEstimatedAlienHate() / alienFactionHateWarValue`, **reduced to 0 to 5 lights** | `GeneralControlsController.RefreshAlienThreatPanel` | the threat panel is on | `gate: !player.IsAlienProxy && TIEffectsState.SumEffectsModifiers(Context.DetectAlienActivity, player, 0) >= 3 && !TIGlobalValuesState.isSpaceCombatEnabled` |
| `known_sites[].region` | `entity.region.displayName` | `IntelAlienEarthAssetListItemController.UpdateListItem` | `entity.VisibleToFaction(player)` | `gate: entity.VisibleToFaction(player)`; drop the whole record when false |
| `known_sites[].kind` | `entity.displayName` | same (`GetDisplayName(player)`) | same | `gate:` as `region` |
| `unknown` | none, written by the mod | none needed | none | `show` |

- **`threat_lights`**: the panel never shows a number. It lights one of five lights
  at each of the ratios 0.2, 0.4, 0.6, 0.8 and 1.0, and lights all five when the
  alien faction has a war goal against the player. Export the count of lights. **The
  number itself would tell the advisor more than the game tells the player.**
- To find the war goal, make the call the panel makes:
  `alien.FindGoals(GoalType.WarOnFaction, alien, player, GoalFilter.none, true)`.
- **`known_sites`** comes from `GameStateManager.AllAlienEntities()`. Three versions
  of `VisibleToFaction` exist: the base one, alien activity and xenoforming. Call it
  on the object so that the right one runs. Never report an entity that fails it, in
  `errors` or anywhere else.

## `mission_log[]`

`GeneralControlsController.OnClickToggleMissionPhaseReport` opens the log. The game keeps its last 60
entries in the save. The mod exports at most the newest 30.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `text` | `TINotificationQueueState.panelSummaryQueue[Missions]`: `itemSummary` | `NotificationScreenController.SetSummaryLogReport` / `NotificationSummaryItemController.UpdateListItem` | `summaryLogFactions` contains the player, as in `UpdateSummaryLogReport` | `gate: item.summaryLogFactions.Contains(player)`; leave the entry out otherwise |
| `date` | `dateTime` | the text begins with it | same | `gate:` as `text` |
| `outcome` | `outcome` | `NewsFeedListItemController.UpdateListItem`; the text of a contested mission says it too | same | `gate:` as `text`; left out for `None` |
| `report` | `notificationQueue`: `itemDetail` of the message with the same `templateName`, `itemSummary` and time; left out if several match and their texts differ | `NotificationScreenController.UpdateNewsFeed` | the message opened as an alert for the player | `gate:` as `text`, the template does not end in `_Permanent` (automated missions never open an alert), and `message.alertFactions.Contains(player)` |

- **Both queues hold the messages of every faction.** `LogMissionOutcome` runs for each
  councilor's mission and is addressed to that councilor's faction, or for a turned one to the faction
  that turned them. So the gate is asked for each entry, and nothing that fails it is counted.
- **`councilor` and `target` are not fields.** `gotoGameState` is the councilor in one kind of
  message and the target in another, and can be one whose name the player does not know. The text
  has the names as the game chose to tell them.
- **`report`** disappears with time: `notificationQueue` keeps 60 messages of all factions and is
  emptied when a save is loaded. How fast it goes depends on how many messages the other
  factions got. That is a faint hint at their number, and is accepted.

## `events[]`

What was done to the player and what changed around them. The same messages as the game's summary panel and
news feed, limited to the kinds in `EventLog.KindOf`, and at most the newest 60.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `text`, `date` | `panelSummaryQueue[Missions]`, `[EarthEvents]`, `[SpaceEvents]` and `[Bombardment]`: `itemSummary`, `dateTime` | as in `mission_log[]` | `summaryLogFactions` contains the player | `gate: item.summaryLogFactions.Contains(player)`; leave the event out otherwise |
| the same | `notificationSummaryQueue` | `NotificationScreenController.SetNewsList` / `NewsFeedListItemController.UpdateListItem` | `newsFeedFactions` contains the player, and it is one of the first 30 that do | `gate: item.newsFeedFactions.Contains(player)`, and stop after 30; leave the event out otherwise |
| `kind` | `templateName`, in the mod's own words | the text says the same | same | `gate:` as `text`; leave the event out if its template is not in the list |
| `report` | as in `mission_log[]` | same | same | `gate:` as there |

- **The text is made when the event happens** (`TINotificationQueueState.AddItem`), not when it is read.
  So reading it cannot tell more than the game told then.
- **Who did it, and to whom, are not fields.** The line about a crackdown says "our adversaries". Only the text
  has what the game chose to tell. A message that does not name the faction is exported as it is.
- **A rival's new hab** is told when the player detects it (`TIFactionState.SetIntel`, `LogHumanHabDetected`).
  The message about its founding (`LogHabFounded`) goes to the founder only.
- **Aliens on Earth** (`alien_abductions`, `xenoforming`, `alien_activity`): the game sends the messages of a sighting
  only to the faction that sights it (`TIRegionAlienActivityState.ActivitySightedByFaction` and its likes for
  facilities, landings and crashes). `LogAlienCouncilorDetected` goes to the
  faction that detects the councilor, and its text gives only the place. The two conditions above are the whole check.
  Two kinds are left out, because they are no sighting on Earth: the messages about the alien nation, and
  `LogAlienHabDetected`.
- **The news goes further back.** A summary list keeps 60 messages of all factions together. The news keeps 60 days,
  and 1,826 days for items about aliens.

## Log file

`log.dat` has the lines of `mission_log[]` and `events[]`, and messages of all other kinds. The
conditions are the same, and are asked for each message. It has its own limits: the newest 900 entries, the newest 100
shots of bombardments (templates that begin with `Rapid_`), and the newest 300 of `payments[]`.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `format_version`, `mod_version`, `session`, `campaign_id`, `game_date` | as in "Snapshot root" | as there | none | `show` |
| `entries[].text`, `date` | `panelSummaryQueue[Missions]`, `[CouncilorSightings]`, `[EarthEvents]`, `[SpaceEvents]`, `[Bombardment]`: `itemSummary`, `dateTime` | as in `mission_log[]` | `summaryLogFactions` contains the player | `gate: item.summaryLogFactions.Contains(player)`; leave the entry out otherwise |
| the same | `notificationSummaryQueue` | as in `events[]` | `newsFeedFactions` contains the player, and it is one of the first 30 that do | `gate: item.newsFeedFactions.Contains(player)`, and stop after 30; leave the entry out otherwise |
| `entries[].kind` | `templateName`, in the mod's own words; `other` for a template without one | the text says the same | same | `gate:` as `text`. The template itself is never written |
| `entries[].report` | as in `mission_log[]` | same | same, asked once, when the line is new | `gate:` as there, and only for a line that came while the mod followed the session; null otherwise |
| `entries[].outcome` | `outcome` | as in `mission_log[]` | same, and `kind` is `mission` | `gate:` as `text`; null for `None` and for every other kind |
| `entries[].trade` | the table of the trade window, see "Trades" | `DiplomacyController` | the player's own window, last seen or as it was when it closed | `show`; no entry if the trade was cancelled |
| `payments[]` | `TIFactionState.Transactions` of the player, see "Payments" | the stock in the top bar | the player's own faction | `show`; without `Daily Income` |
| `number`, `kept_from`, `errors` | none, written by the mod | none needed | only entries that pass the gates are numbered | `show` |

- **`outcome` only for missions.** `LogArmyCompletesOperation` and `LogHabAssaultFailed` set it as well. The first goes to
  all factions, by default not to the news feed, whose icon is the only place that shows an outcome, and its text
  does not tell a critical success from another. `mission_log[]` cannot have these: by the game's templates they go
  to `EarthEvents` and `SpaceEvents`, and in `Missions` only `LogMissionOutcome` and its variants set an outcome.
  `events[]` has no outcome.
- **`report` is asked once.** `alertFactions` goes by the player's alert settings of now. Asked again later, it could give
  a report that the player never saw. For lines that are there in the first pass after a load, or after the mod was
  turned on, the settings of their time are not known, so they are written without a report.
- **`CouncilorSightings`** is a list of the same panel: `UpdateSummaryLogReport` treats all of them alike.
  `LogEnemyCouncilorLocationDetected` makes its text from `CouncilorView`, so a councilor that the player cannot
  identify is an unknown one there too.
- **Events with a choice**: `AlertNarrativeEvent` goes to the faction that is asked, with the question as its report.
  `LogNarrativeEventResolution` goes to those that the event's `logPublicity` names, so a `choice_result` can be that of
  another faction, if the game tells the player.
- **The mod keeps an entry after the game has dropped it**, up to the limits of the file, for as long as the `session`
  lasts. The player was told it then, and the entry has the text and report of that time. Each load of a save, and each
  change of the player's faction, starts a new `session`, and the log starts again from what the game still has.
- **Not in it**: messages that are only a pop-up or only in the list of timers, because neither of the two conditions covers
  them. By default those are `LogOrgPoolOverfull`, `LogOrgsForcedToPool`, `LogArmyTeleportedToLegalRegion`,
  `LogArmyAnnexationCancelled`, `LogAlarmTriggered` and `LogDecommissionModuleComplete`. The player can also turn off
  the news feed for a kind of message, and one that has no other list then goes missing here. Nor is
  `factionSpecificDetail`, which some pop-ups add below the report.

### Payments

All of this is from the disassembly of 1.0.65, not checked in the running game.

- **Whose**: `Transactions` of the player's faction only. `AddToCurrentResource` adds a row for each change of that
  faction's stock, and the save keeps it. A new row removes the rows of its own label that are
  older than 12 months. The rows of a label stay until it gets a new row.
- **Known to the player**: each row is a change of a stock that the top bar shows to them all the time, mostly from their
  own act. What the player might not know is *why* some stock changed: `Transfer to <faction>` and
  `Transfer from <faction>` name the other side. So the label is never written. `PaymentList.Reasons` turns the labels in
  the game's code into a fixed word, and everything else, those two included, is `other`.
- **Other labels**: a mission's `dataName` is `mission`, the class of an operation is `operation`, and `Effect.…` is
  `effect`. A change without a label gets a number made from the call stack, and is `other`. The refund of a cancelled
  mission is one of those.
- **Reading leaves the game as it is**: `Transactions` is a public field, and so are `Resource`, `Amount` and `Date`.

### Trades

All of this is from the disassembly of 1.0.65, not checked in the running game.

- **The game never sends a message for a trade**, so the mod compares the last look at the table before the window closed with
  what is there after.
- **The table after a trade is not the table that was traded.** `OnClickTradeButton` removes the window's listeners only
  after `ProcessTrade`. By then `OnResourcesUpdated` has lowered each amount to what the player has left (5 given of 8 says 3),
  and `RevalidateOrgsInTrade` and `RevalidateHabsInTrade` have switched off rows of what has a new owner. So the amounts are
  those of the new `Trade Debit` and `Trade Credit` rows. Orgs and habs are those still on the table, and those seen
  before, or in a row that is off, that the other side has now. Projects, treaty and intel are read from the table
  as it was left, which a trade does not change. Better relations are as last seen before: they depend on one side being empty.
- **Made or cancelled**, the surest sign first (`Deals.Judge`):
  1. A new `Trade Debit` or `Trade Credit` row since the window opened: made. `ProcessTrade` carries out the whole deal at once.
  2. A treaty of the table that is in force and was not before: made.
  3. The refund of the Contact mission when the window closes: cancelled. `DiplomacyClose` calls `CleanUpDiplomacy`, which
     aborts the mission. `AbortMission` pays back `TIMissionState.resources`, as Influence without a label, so only a new row
     of exactly that amount counts. `CompletedTrade` does not pay back. For another faction's offer the refund and the
     price are theirs, and neither is read.
  4. A resource on the table and no row as in 1: cancelled.
  5. An org or hab with its new owner, or a project among the player's `availableProjects`: made. If one of these or a treaty
     was on the table and none has changed: cancelled.
  6. Otherwise it is not known (`completed` null): only intel exchanged once, or a project given for nothing or for such intel.

  If the end of the trade could not be read, only the first of these is asked, and without a new row `completed` is null
  whatever was on the table.
- **Another window in its place** between two looks, for another faction or another Contact mission
  (`NotificationScreenController.activeMission`, private, or `diploMission` for an offer): the table is then the new
  one's, and the old trade is told from the last look and the ledger.
- **Can still be wrong**: another faction's offer with only orgs or habs, closed without a trade, if one of them goes to the
  other side for another reason within the same second.
  Also a trade of only orgs, habs or projects, made in the same moment as another mission of the same price is
  aborted. That trade is then missing.
- **Missed**: a window that opens and closes between two looks (about 1 second), or while the mod is off. Its
  resources are still in `payments`.

## `player_objectives[]`

`ObjectivesScreenController` lists these for the player's own faction. Only
`player.GetObjectivesByTypeAndStatus(type, Unlocked)` is asked, for its four types: a locked objective is not named
anywhere, nor counted.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `name`, `type` | `displayName(player)`, `objectiveType` | `SetSelectedObjectiveEntry` | unlocked | `show` |
| `text` | `solutionUnresolved(player)` | `TIObjectiveTemplate.fullDescription` | unlocked, and `HasChildMilestone` is false | `show` |
| the same | the same of each of `GetChildMilestones`, numbered, "(done)" after one whose milestone the player has | `TIObjectiveTemplate.fullParentMilestoneDescription`, which says "done" by colour | unlocked, and `HasChildMilestone` is true | `show` |
| `needs` | the prerequisites of `targetProjectTemplate`, `targetTechTemplate` or the project of `targetHabModuleTemplate`, and that project | the red lines of `TIObjectiveTemplate.NeededTechsAndProjects` | as the first `text`; empty in the other form, which leaves the techs out | `show` |
| `needs[].or` | `AltTechPrereq0`, `AltTechPrereq1` | "or ..." in the same lines | `IsEverAvailableToFaction(player)` for both | `show` |

- **The story text is left out**, although the screen has it.
- **`count` and `progress` are never filled in.** The screen has numbers only among the conditions for victory
  (`SingleVictoryConditionDescriptionWithScore`), which searches all space assets. `targetCount` is shown nowhere.

## Odds file

The screen shows a chance only in the mission phase
(`CouncilorMissionCanvasController.SetMyCouncilorPanel`), and only for the player's
own councilors.

| Field | Game member | Screen method | Condition | Verdict |
|---|---|---|---|---|
| `format_version`, `session`, `complete`, `evaluations`, `cap`, `errors` | none, written by the mod | none needed | none | `show` |
| `game_date` | `TITimeState.Now()` | `GeneralControlsController.Refresh` | none | `show` |
| `entries[].councilor` | one of the player's councilors | `CouncilorMissionCanvasController.UpdateMyCouncilorPanel` | mission phase | `gate: InMissionPhase()`; no entries otherwise |
| `entries[].mission`, `.mission_name` | `TIMissionTemplate.dataName`, `displayName` | `CouncilorMissionCanvasController.UpdateCouncilorActionBar` / `UpdateAllMissionData` | the button is enabled, see "Missions that a councilor can be assigned now" | `gate:` button enabled; no entry otherwise |
| `entries[].target` | each result of `mission.GetValidTargets(councilor)` | `CouncilorMissionCanvasController.FillOutTargetDropdown` | none beyond the call itself | `show` |
| `entries[].certain` | `!mission.ContestedMission` | `CouncilorMissionCanvasController.UpdateMissionModifiers` (shows "100%") | none | `show` |
| `entries[].resource` | `mission.cost.resourceType` | `CouncilorMissionCanvasController.UpdateResourcePanel` | `cost != null && cost.MeetsCondition(councilor)`; `null` means no cost, not hidden | `show` |
| `entries[].chances[].spend` | `mission.cost.GetCost(step, councilor, null)` | `CouncilorMissionCanvasController.OnResourceSliderChangedValue` | see "The spend slider" | `show` |
| `entries[].chances[].worked_out` | none, written by the mod | none needed: the player can set the slider to that step | none | `show` |
| `entries[].chances[].chance` | `mission.resolutionMethod.GetSuccessChance(mission, councilor, target, spend, false)` | `CouncilorMissionCanvasController.FillOutTargetDropdown` / `UpdateMissionModifiers` | none; shown to a whole percent, rounded down | `show` |
| `skipped_missions[].councilor`, `.mission`, `.mission_name` | as in `entries[]`, for the seven missions with `TIMissionCondition_VictoryCondition` | `CouncilorMissionCanvasController.UpdateCouncilorActionBar` | `CanAfford` only. The targets are not asked for (see "Random numbers"), so the button can be disabled | `show` |
| `not_computed[].councilor`, `.mission`, `.spend_level`, `.targets_missing` | none, written by the mod | none needed | may name only a councilor and mission that pass the gates above | `show` |

- **`target.name`** must be built as `FillOutTargetDropdown` builds it. For a
  councilor that is `displayNameCurrent`, which can be "Unknown". Never use
  `councilor.displayName`. For one without basic data, add the place that the dropdown
  shows, as in "Unknown (Seoul, South Korea)": it is all that tells two of them apart. It is
  `CouncilorView.locationString(true)`, under the rules for `location` in `councilors[]`. The
  longer text also names the fleet of a ship, so check that fleet's name too. Without a
  visible place, write "Unknown". The place is decided together with the ID.
- **`target.id`** of a councilor follows the rule for `id` in `councilors[]`. It is
  decided once per sweep, so that one councilor has one ID in all rows.
- **`chance`**: the screen calls `Utilities.VariableTruncate(chance, 2)`. Export that,
  not the raw number. The raw number depends on the target's hidden attributes, and
  the extra digits would help to work them out.
- **`worked_out`**: the sweep asks the game for up to four steps of the slider: none, the largest, a half
  and a quarter. The other steps are worked out by `SpendFormula` from the chance without a
  spend, before the cut, and then cut in the same way. That uncut chance never leaves the
  mod. No call to the game is added. The step is left out unless the formula gives every
  chance that the game did compute, to 0.0001. A level that is worked out is not in
  `not_computed`.
- **`above_stock`**: one step more than the stock allows, where only the stock and not
  `MaxSliderSteps` ends the slider. The screen does not show this step until the player has the resource. Its chance
  comes from `SpendFormula` under the same condition and cut as `worked_out`, and the game is never asked for
  it. Its price is `TIMissionCost_Bonus.GetCost(step)`, `2^(step - 1)` units, which depends on the step alone.
  It is left out when the player cannot pay even the first step, because the formula needs two chances from the game.
- **`targets_missing`** counts targets from the list the screen shows in full, so it
  does not reveal a hidden object.

## Screen file

`screen.dat` says what the player has open. What a screen shows is no secret, but the game keeps
a selection after its panel is closed or hidden, and a panel can stay open after its hab or fleet is out of
sight. So each selection is read only while its panel, tab or overlay is open, and goes through
the condition for its kind in "Kinds of selected things".

| Field | Game member | Condition |
|---|---|---|
| `format_version`, `session`, `errors` | none, written by the mod | none |
| `game_date` | `TITimeState.Now()` | none |
| `paused`, `speed`, `waiting_for_answer` | `GameTimeManager.Paused`, `.CurrentSpeedSetting.description`, `.isBlockedByPrompt`, all in the top bar | none |
| `screen` | the type of `CanvasManager.ActiveInfoScreen`; without one, `isSpaceCombatEnabled` or `PrecombatControllerCanvas.Visible()` | none |
| `tab` | `TabbedPaneManager.activeTab`, compared with the tabs of that screen; on the map, `NationInfoController.nationTabManager.activeTab` | that screen is open; on the map, the nation panel is visible (`NationInfo.Visible()` and `nationPanelCanvas.enabled`) |
| `own_panel`, `detail_panel` | `GeneralControlsController.UISelectedAssetState`, `.UIOtherSelectedState`. Closing a panel clears them, but a full screen only hides the panels (`NationInfoController.AutocloseNationPanel`) | `screen` is `map`, and the condition in "Kinds of selected things" |
| `chosen`, council | `currentCouncilor`; `selectedCandidate`; `selectedOrgTop`, `selectedOrgBottom` | `councilorSingleCanvas`, `candidateDetailCanvas` or the org's own panel is visible |
| `chosen`, habs | `habToDisplay`, the module in `selectedModule`, and `prospectiveModule` | that screen is open; the last only while the list of modules to build is, and only for a hab with `hab.VisibleToFaction(player)` |
| `chosen`, fleets | `selectedShip`; `constructionManagerSelectedDesign` | the tab for it is open |
| `chosen`, research | `cachedSelectedTech`; `selectedProjectEntry`, `selectedTechEntry` (all private) | the panel or overlay for it is open; a project also needs `!ShouldHide(player)` |
| `dialogs[].kind` | `activeSelf` of the panels of `NotificationScreenController`, as the game asks before it shows the next message; `Visible()` of the codex and the main menu | none |
| `dialogs[].title` | `currentItem.itemHeadline` (private) | the alert box is open |
| `choice.text` | `currentItem.itemDetail` (private), what `PrepAlert` puts into the window | the alert box is open, `currentItem.narrativeEventAlert`, and `narrativeEventButtonsPanel` is active |
| `choice.options[].label`, `.detail` | the texts already set: `optionButtonText[i].text`, and the field `BodyText` in `optionButtonDetail[i].parameterizedTextFields` | the same, and the button is active |
| `choice.options[].available` | `optionButtons[i].interactable`; null while `TIInputManager.receivingInputForNarrativeHotkeys` is false | the same |
| `trade.deal` | the rows of `playerTableItemsContent` and `aiTableItemsContent` that are active: `itemType`, `factionResource` with `quantitySendInput.text`, `orgReference`, `habReference`, `projectReference`; `aiTableTreatyItem`, `aiTableExchangeIntelItem`, `aiTableHateReductionItem` | the trade window (`factionDiplomacyTradeUIObject`) and its body (`tradeBodyObject`) are active in the scene. A minimized window is not shown |
| `trade.offers`, orgs, habs, projects | the rows of `playerBankItemsContent` and `aiBankItemsContent` with a `dealTableLink`: `itemType`, and of the linked row `orgReference`, `habReference`, `projectReference` | the same. Also rows of a part that is folded: one click shows them. The councilor who has an org is named only as in `councilors[].orgs`; otherwise `councilor` is in `unknown` |
| `trade.offers`, `can_add` | `button.interactable` of the row | the same |
| `trade.offers`, `resources` | `quantityText.text` of the rows of resources that are active | the same, and at least one is active. The player can fold them, and then they are in `unknown` |
| `trade.offers`, `limits` | `quantityOwnedText.text` of the row on the table, what is left, plus `quantitySendInput.text` | the same, and that row is active |
| `trade.offers`, `treaties` | `aiBankTreatyItem` with `aiTableTreatyItem.treaty`; `aiBankExchangeIntelItem` | the same, and the row is active |
| `trade.answer`, `.attitude` | the texts already set: `aiFeedbackDialogText.text`, `aiFactionAttitudeText.text` | the same |
| `trade.can_accept` | `executeTradeButton.interactable` | the same |
| `trade.their_offer` | `isThisAnAIOffer` (private) `&& !touchedAIOffer`. The words of the window say the same: `TradeValueOffered` | the same |
| `mission_phase` | `InMissionPhase()`, `factionsSignallingComplete.Contains(player)` | none |
| `assigned_missions`, `without_mission` | `activeMission` of the player's own councilors | mission phase |
| `mission_being_assigned` | `UITargetingMode` as `TIMissionTargeting`, and `currentTarget`, `resourcesSpend` (private) of `CouncilorMissionCanvasController` | mission phase, and the selected councilor is the player's |

### Kinds of selected things

| Kind | Condition for the name and ID; without it the name is "Unknown" and there is no ID |
|---|---|
| councilor | the player's, or `HasIntelOnCouncilorBasicData`; otherwise "Unknown" with the place, if the player knows that |
| hab, hab_module | `hab.VisibleToFaction(player)` |
| fleet | `fleet.VisibleToFaction(player)`. Without a stored name the name is "Unknown", and the ID stays, as in the snapshot |
| ship | the player's own |
| alien_site | `site.VisibleToFaction(player)` |
| nation, region, control_point, army, org, faction, space_body, lagrange_point, orbit, hab_site, space_facility | none: selected on a screen that shows it |
| candidate, ship_design, tech, project, module_to_build | none beyond the condition in the table of fields. They have a name and no ID |
| other | always "Unknown" |

### Notes on the screen file

- **`choice`** is read from what the window shows. `FillOutOptionButtons` sets the texts when the window opens, and
  `OnResourcesUpdatedWhileNarrativeEventActive` sets them again when the player's stock changes, so they are current.
  The methods that make them (`optionButtonDetail`, `OptionDetail`, `ValidOption`) are never called. For some factions
  `OptionDetail` writes only that the details are hidden, and then that sentence is all there is to export.
  `TooltipTrigger.SetText` puts the tooltip into the field `BodyText`. `TMP_Text.text` returns the stored text;
  after a text was set in another way it first clears a flag of that label, which nothing in the campaign reads.
- **`available`**: the window opens with all buttons off, and `EnableNarrativeButtonWithDelay` enables the valid ones
  after `notificationReceiveInputDelay`. `EnableNarrativeButtonHotkeysWithDelay` sets the flag after the same delay, and
  a press clears it.
- **Which option was chosen cannot be read.** `OnOptionButtonPressed` passes the number to `SelectNarrativeEventOption`,
  and `ExecuteNarrativeEventOption` to `LogNarrativeEventResolution`. Neither the message nor the campaign keeps it. The
  text of the result often tells.
- **`trade.deal`** has only what lies on the table. The rows of both are made when the window
  opens, and only those on the table are switched on. Closing leaves the table as it was, so the window itself is
  asked first, and nothing is read from the last trade. `DiplomacyController` and `TradeAI` are never asked for anything:
  `EvaluateTrade` writes the offers, and its scores and the faction's hate stay hidden behind the words that the
  window shows. Control points cannot be put on the table in this window.
- **`trade.offers`** has the lists beside the table. `LoadBankValues` fills them once, when the window opens, without an
  intel check: the other faction's orgs that the player may have (`IsEligibleForFaction`) and that no councilor needs
  (`CanRemoveOrg`), its habs and its finished projects. The tooltip of an org is the same `description` as in the player's
  own lists. So each org is read once for each opened window, one in a step. If the window changes meanwhile, the
  file has no `offers` until the next pass. The rows of the window before stay until the end of the frame in which it
  opens. `CleanupOldTradeItems` sets their `isValid` to false, and the prefabs have it true, so those rows are skipped.
- **`resources` of the other faction is usually the part that it gives.** `LoadBankValues` writes the whole stock into the
  list. On the first `FactionResourcesUpdated` after that, `OnResourcesUpdated` replaces it by the result of
  `TradeAI.GetMaximumTradeQuantity`, also for what is on the table. For a computer player this is a part of the stock, for the
  player all of it. In the one window seen in the game, nothing was on the table and it was the part already: Money
  2013 of a stock of 5000, Boost 3 of 9.7 (seen in the running game). The file does not say which of the two it is.
- **`limits`** is the same part, from the row on the table, so it is there only for what is on the table. It follows each
  key: the field's `m_OnValueChanged` calls `OnValueChanged` (read from the bundle `ui`), which leaves the old number while
  the field is empty, and then `limits` is unknown.
- **`their_offer`** (disassembly, not seen in the game). `EvaluateTrade` enables the button when it holds, before it looks
  at the value. `Setup` runs for each opened window. It sets `isThisAnAIOffer` to false, and only for an offer of the other
  faction, after `PreFillTable`, `touchedAIOffer` to false and `isThisAnAIOffer` to true. So nothing is left from the window
  before: an old `touchedAIOffer` does not count while the player's own window is open.
  - Each click on a row of either list or of the table, and each new amount, sets `touchedAIOffer`. Nothing but `Setup`
    takes it back, so a change that is undone still counts. Clear does not set it: `their_offer` stays true with an empty table, and
    `can_accept` is false.
  - `OnResourcesUpdated` calls `OnValueChanged` for every row of a resource, also without any action of the player. The offer then
    counts as changed for the game too, and the button follows the value from then on.
- **What a row does not say**: that the other faction agrees, or which of its orgs are not in the list and why.
- **Every member is a field, or a getter that stores at most a template,** except for the orgs in `trade.offers`: for
  the player's own pool `SufficientCapacityForOrg` fills the caches listed in "Reads that write". Nothing here opens,
  refreshes or selects anything.
- **Not exported:** orders being planned for a fleet or an army, and the filters and sort order of lists.
- **Nothing for the nations screen.** It has no selected nation. `NationsScreenController.nationOpenedStatus`
  would say which rows are opened, but in 1.0.65 no code adds an entry to it (disassembly, not checked in the
  game), so it would always say that none is.
- **IDs** only for kinds that the snapshot or the odds list, so an army or a candidate has none.

## How the screens work

### Contributions to a global tech

`ResearchPanelController.UpdatePanel` reads `TechProgress.factionContributions`
for every faction. `FactionContributionListItemController.UpdateListItem` prints each
one as a whole number. There is no intel check.

### Techs and projects in the tech tree

The tree shows every tech, also those not reached yet, but not every project. `ResearchScreenController.InitializeFullTechTree`
builds the tree from `GetAllTechs()` and `GetAllProjects()`.
`ResearchScreenController.ToggleTechVisibility` then hides each item whose
`ShouldHide(player)` is true. `TIGenericTechTemplate.ShouldHide` returns false and
`TITechTemplate` does not override it, so no tech is hidden.
`TIProjectTemplate.ShouldHide` does override it, and hides some projects by faction,
objective and prerequisite. Only name a project the player has not unlocked when
`ShouldHide(player)` is false.

### Known habs and fleets of other factions

"Known" means `HasIntelOnSpaceAssetLocation`, 0.1. There is no higher level for any of
these.

- **Hab modules:** every module, by name, with icons for under construction,
  decommissioning and no power.
  `SpaceObjectDetailController.UpdateHabSectorsList` / `SectorsListItemController.UpdateListItem`.
- **Hab crew:** shown only when the owner is an active human faction, so never for an
  alien hab. `HabitatsScreenController.UpdateHabPreviewDisplay` checks
  `IsActiveHumanFaction`, not intel.
- **Fleet ships:** the number and the class of each, alien ships included.
  `SpaceObjectDetailController.UpdateEnemyFleetObjectCanvas` /
  `ShipsInFleetListItemController.SetListItem`.
- **Fleet crew:** only in the ship tooltip, `TISpaceShipTemplate.quickSummary`. For an
  alien ship it depends on the project `Project_TheirWarships` and on distance.
- **Fleet destination:** shown once the transfer has launched, or always for a
  permanent ally. `FleetsSceenFleetListItemController.ShouldShowTransitData`. Before
  launch, `UpdateEnemyFleetObjectCanvas` skips a pending `TransferOperation`, so the
  player is not told that one is planned.

The schema has no crew field.

### The spend slider

`CouncilorMissionCanvasController.UpdateResourcePanel` sets the resource, the minimum and the maximum.

- **Resource:** `mission.cost.resourceType`.
- **Which control:** a slider when `cost` is a `TIMissionCost_Bonus`; a fixed amount
  when it is a `TIMissionCost_Flat`; neither when `cost` is null or
  `cost.MeetsCondition(councilor)` is false.
- **Minimum:** step 0, which costs 0. The method sets the slider to 0. No code sets
  the slider's own minimum, which is in a Unity asset that these tools cannot read.
- **Maximum:** `councilor.CurrentMaxSliderSteps(mission, 1.0, true, false)`, clamped to
  between 0 and `councilor.MaxSliderSteps()`.

**The stockpile limits the maximum.** `TICouncilorState.CurrentMaxSliderSteps`
starts from `MaxSliderSteps()` and steps down until the cost is no more than
`GetCurrentResourceAmount`. It first adds back what the councilor's current mission
already spends, if that uses the same resource.

The slider counts steps, not resources. `TIMissionCost_Bonus.GetCost` turns step `s`
into 0 at step 0, then `2^(s-1)`, multiplied by `missionMoneyMultiplier` for Money.
Pass that cost to `GetSuccessChance`, not the step.

For a fixed cost there is one spend: `cost.GetCost(0, councilor, null)`.

### Targets in the mission screen

The screen shows every target that `GetValidTargets` returns. Every `TIMissionTargeting_*.Activate` stores the result of
`mission.target.GetValidTargets(mission, councilor)` in `possibleTargets` unchanged.
`TIMissionTemplate.GetValidTargets` makes the same call.
`CouncilorMissionCanvasController.UpdateAllMissionData` passes that list to
`FillOutTargetDropdown`, which adds one row for each target. For a contested mission it
also sorts them.

The separate panel for org targets (`SetOrgTargetPanel`) stops at a maximum built from
the number of factions and the org limits. The dropdown has no such limit.

### Missions that a councilor can be assigned now

`councilor.GetPossibleMissionList(true, true, true, null, false)`, as in
`CouncilorMissionCanvasController.UpdateCouncilorActionBar`. The arguments mean: only
missions that suit where the councilor is, sorted, none if detained, with every org,
ignore planned orgs.

The list includes missions whose button is disabled.
`CouncilorMissionButtonController.SetMissionData` enables a button only when both of
these are true:

- `mission.CanAfford(councilor.faction, councilor)`
- `mission.GetValidTargets(councilor).Count > 0`

## Reads that write

`tools/writes.py` was run on every line of `contract/game-api-allowlist.txt`, and again with `--wide`, which also
follows overrides ("How the random numbers were checked" has the command). Most writes are caches of a template, a
singleton or a per-frame result. These are not:

| Member | What it changes | What to do |
|---|---|---|
| `TISpaceFleetState.GetDisplayName(player)` | If the player has no name for the fleet, it makes one and stores it in `displayNameByFaction`, which is saved | Call it only when `displayNameByFaction` (private) already contains the player. `TIFactionState.SetIntel` adds the name when the fleet is first detected, so a known fleet normally has one. If it does not, write "Unknown" and put `name` in `unknown` |
| `TISpaceFleetState.GetLocationDescription`, `TIUtilities.GetLocationString`, `CouncilorView.locationString`, `CouncilorView.currentMissionTargetDisplayName` | They call `GetDisplayName`, so the same thing when the place or target is a fleet | Do not call `GetLocationDescription`. For the others, check first whether the object is a fleet, and apply the rule for `GetDisplayName` |
| `GetMonthlyIncome`, `GetYearlyIncome` | They recalculate a stale income and can raise `FactionResourcesUpdated` | Pass `true, true`. The cached value is then returned and nothing is written. A stale value is not exported: loading a save sets every stored income to 0 until the game refreshes it. Research is never marked clean, so a stored 0 counts as stale. A stale **mission control** income is `GetMaxMissionControl()`, which `GetYearlyIncome` would store: base income, orgs, control points, hab modules and one effect. It never asks for an attribute, an income or a condition, and leaves the stored values as they are |
| `GetMissionControlUsage()` | It recalculates a stale total and can raise the same event | Read the `missionControlUsage` property. While its flag says stale, add up the three parts instead: `GetMissionControlRequirementFromShips()`, `GetMissionControlRequirementFromHabs(true)` and `GetMissionControlFromRefits()`. They store only templates |
| `GetSuccessChance`, for a mission with the modifier `SpaceSupportShortage`, `TargetBroke`, `TargetNegativeInfluence` or `AttackingForceSize`, **another faction's** totals | It calls `GetMonthlyIncome` and `GetYearlyIncome` without those arguments. The first read of a stale income or mission control usage stores the new value. At midnight the game refreshes what is still stale, and adds the income to that faction's stockpile. `FactionResourcesUpdated` does not reach the mission screen, which listens for the player's faction only. `CouncilGridController` listens for every faction, but returns unless it is the player's. `DiplomacyController`, the trade window, listens for every faction and does not check: `DiplomacyTableListItem.OnValueChanged` sets `touchedAIOffer`, as if the player had changed the offer. `MCBasedAlienHate` reads the saved `missionControlUsage` | **Accepted.** `CouncilorMissionCanvasController.FillOutTargetDropdown` makes the same call for every target as soon as the player picks a mission. `missionControlUsage` is saved, so a save can show the refreshed number. **Not while a trade is open:** the sweep waits while `TIPromptQueueState.ActivePlayerHasSaveBlockingPrompt()` is true. `PromptFactionContactMakeOffer` is in its list until the trade window closes, also while it is minimized. The game waits for the same list before it plans missions |
| The same, **the player's own** totals | The event sets the spend slider to 0. `AttackingForceSize` asks for `DailyHabBoostShortage`, which reads Boost and all of `TIResourcesCost.spaceResources` | **Refused while stale.** The whole sweep waits until `dirtyResourcesTracker` (private) says that the player's Money, Influence, Boost, mission control and every space resource are clean, and `missionControlUsageDataDirty` (private) is false. The game's top bar refreshes them. No odds call asks for Research, Operations or Projects |
| `GetValidTargets`, for a mission with the condition `SufficientMissionControl` | It reads the player's mission control income and usage, and can raise the same event | The same wait |
| `TICouncilorState.GetAttribute`, reached by `CouncilorView.GetAttribute`, `research_month`, `GetValidTargets` and `GetSuccessChance` | The first call after a clear stores the final value in `cachedFinalAttributeValues` | **Accepted, Loyalty included.** The value comes from the base attribute, traits without a condition, active orgs and a fixed maximum. It asks `ApplyTraitStatValue` for mode 2, which leaves out traits with a condition. Every change to one of these clears the store, so it does not matter who asks first. Storing Loyalty does not show it: the `attributes` and Loyalty gates still apply |
| `TICouncilorState.GetClampedMaxStatValue`, reached by `SufficientCapacityForOrg` | The first call after a clear stores an attribute's maximum in `_clampedMaxStatsCache` | **Accepted**, for the same reasons: a fixed maximum and traits without a condition, and `SetAttributesDirty` clears it with the final values |
| `TICouncilorState.GetCandidateAugmentations` | It reads the final attributes and their maximums, as in the rows for `GetAttribute` and `GetClampedMaxStatValue` | **Accepted**, for the same reasons. The council screen makes the same call for the color of the XP of each own councilor |
| `CanProspectWithProbe(body, false)` | It stores each body that the player can explore in `cachedCanExplore` (private, not saved), and nothing takes one out again | **Accepted.** It stores only a true answer, and the Intel screen asks the same for every body when it opens. With `true` it would also build operations and costs: never pass that |
| `OpVisibleToActor` of the probe and the platform, `EligibleforColonization` for an outpost | `EligibleforColonization` asks the same and stores the same | Accepted, as for `CanProspectWithProbe` |
| `LaunchProbeOperation.EarthCost`, `TIHabModuleTemplate.CostFromEarth`, `.BoostCostFromEarth` | The orbit calculation stores a body's position for the current time in `globalPosition`, and the faction's construction modifiers for one frame | Accepted: caches with their time or frame beside them, which every moving object on the map fills. `new LaunchProbeOperation()` is **not** used: the constructor can add to the game's templates. The mod takes the operations from `OperationsManager.operationsLookup` |
| `BoostCostFromEarth` of a mine (`mine_boost`) | `escapeVelocityforMining_kps(faction)` stores one value per body, not per faction, until the next load. At Luna a human faction gets a lower value than the aliens, and the first to ask decides it for all | **Accepted.** Not saved. The Intel screen's tooltip for Luna makes the same call with the same faction. If the mod asks first, the aliens' mine at Luna is cheaper than if they had asked first |
| `TIOrgState.get_adjustedIncomeMoney_month`, `get_adjustedIncomeResearch_month` | With a scenario rule `orgGlobalGDPSensitivity` or `orgGlobalResearchSensitivity` above 0, they store `cachedGlobalGDP` or `cachedGlobalResearch`. No template of the game sets either | Accepted: see "`GetSuccessChance`, through an income" |
| `GetControlPointMaintenanceFreebieCap` | It reads the Persuasion, Command and Administration of each active councilor, so it can be the first to store them, as in the row for `TICouncilorState.GetAttribute` | **Accepted**, for the reason in that row. The top bar makes the same call |
| `GetBaselineControlPointMaintenanceCost`, `ControlPointMaintenanceCost` | The first read stores `cachedGlobalGDP_CampaignStart` and `fixedPCGDPToRaiseBaseCPMaintenanceCostBy1`, which is saved | **Accepted**: both come from the start of the campaign and do not depend on who asks first. That is true only for the installed data. `get_globalGDP_CampaignStart` takes the claims with `initialOwner` that pass `TIBilateralTemplate.BilateralIsActive`, and a claim with a `projectUnlockName` passes only once some faction has done that project. None of the 1,089 such claims in `TIBilateralTemplate.json` has one. **Check this again after a game update.** The top bar reads them for the player's points |
| `unrestRestState`, `GetMonthlyUnrestMovement` | The first read stores `cachedGlobalGDP_CampaignStart` and `fixedPCGDPToReduceUnrestBy1`, which is saved | **Accepted**, for the reason in the row for `ControlPointMaintenanceCost`: it is `globalGDP_CampaignStart` times a constant. The daily update of every nation and the nation panel read it too |
| `InvestmentPointDirectPurchasePrice` | The same as `ControlPointMaintenanceCost`, which it calls. It also stores `TIGlobalConfig.requiredInvestmentPoints`, a table of the `priority_` settings | **Accepted**: the table holds settings only, and the campaign's own multiplier is applied after it is read |
| `TIFactionState.GetTotalStat`, reached by `GetSuccessChance` through the modifiers `JointCouncilStat`, `OrgPoolDefense`, `JointControlPointStat`, `OwnedControlPoint` and `ExtractionDefense_JointCouncilStat` | It stores the sum of a council's attribute in `cachedTotalStats`. Only a trait, attribute or org change clears it. A councilor without active orgs who is detained, released, killed or dismissed does not, so the time of the first read can matter. `RollToAddProjectTrigger` reads the sums too | **Accepted.** The mission screen reads the same sums for every target as soon as the player picks a mission |
| `GetSuccessChance` | `TIMissionModifier_ResourceSpent.GetModifier` keeps its resource argument in `heldResource` on the shared modifier object. It is not saved | Accepted: its only reader is that class's `displayName`, for a label, and the mission screen sets it the same way |
| `GetSuccessChance`, through an income | The first read stores `cachedGlobalGDP` and `cachedGlobalResearch` until another save is loaded | Accepted: the player's own Money and Research on the top bar normally read them first |
| `TIHabState.OkayModules`, reached by `GetValidTargets` and `GetSuccessChance` | It is cached for one frame. `BeginDecomissionModule`, `CancelDecommission` and `CompleteDecommission` do not clear it. If the mod fills it and one of them follows in the same frame, code later in that frame reads the old list | Accepted: the game's own screens fill the same cache |
| `TIOrgState.CouncilorCanAcquire` | For a councilor on a fleet in transfer, `TISpaceFleetState.get_inEarthSystem` asks for the fleet's position at the current time. `Trajectory.PositionAtTime` then also brings the fleet to that time: the phase of its flight, and the propellant and delta-v of its ships. If delta-v is used, `TISpaceShipState.ConsumeDeltaV` raises `ShipDeltaVChange` for the ship, which the operations panel and the combat screens listen for | **Accepted.** The map makes the same call for each moving fleet whenever the time has changed (`SpaceObjectPositioning.OnUpdate`), and so raises the same event, and `OrgItemView.IsAssignable` asks the same for each org on the council screen |
| `TINationState.ValidPriority` | For the Environment priority, `BestCurrentSustainabilityValue` keeps its result for one frame. It is one number for the whole game, made of campaign settings and one sum of effects | Accepted: `TIEffectsState.ProcessContextUpdate` works it out again when that sum changes, and the nation screen fills the same cache |

The mod may be the first to evaluate a value where that makes no real difference compared with the
player looking at the game's screens. All of these reads still wait while the game plans the other
factions' missions on another thread, because that code uses the same stores.

### Random numbers

- `TIMissionResolution_Contested.GetMissionOutcome` draws one. Never call it.
- `GetSuccessChance` does not. This was checked through every modifier that
  `TIMissionTemplate.json` uses.
- `GetControlPointMaintenanceFreebieCap`, `GetBaselineControlPointMaintenanceCost` and
  `ControlPointMaintenanceCost` do not. They also never reach an income method or raise an event.
- `unrestRestState`, `GetMonthlyUnrestMovement`, `CanDirectInvest` and
  `InvestmentPointDirectPurchasePrice` do not either, and never raise an event.
- `GetValidTargets` can, for one kind of mission. `TIMissionCondition_VictoryCondition`
  can value fleets by simulated combat, and that code draws random numbers. Seven
  missions use it: `ResistWin`, `DestroyWin`, `AppeaseWin`, `EscapeWin`, `SubmitWin`,
  `CooperateWin` and `ExploitWin`. **Do not call `GetValidTargets` for a mission whose `conditions` contain
  one.** All seven are automatic, so no chance is lost.
- **This depends on the installed trait data.** `GetAttribute`, `research_month`,
  `GetValidTargets` and `GetSuccessChance` evaluate trait conditions, and a condition that
  values fleets could draw. `TITraitTemplate.json` uses 8 kinds and none does:
  `TICouncilorCondition_bInHomeNation`, `TIFactionCondition_efResourceValue`,
  `TIGlobalCondition_bNuclearWeaponsUsed`, and `TINationCondition_fCohesion`, `_fDemocracy`,
  `_fEducation`, `_fInequality` and `_fUnrest`. A mod or a game update that adds one breaks
  this, and no test would notice.
  One more condition, on the trait `Ethical`, has no type. It becomes the base class
  `TICondition`, which always passes without a draw. After a game update, run
  `tools/trait_conditions.py`.
- **AI goals are checked on the way, and those checks do not draw.** `AI_AtWarWithFaction`, which an
  income also asks because of resources that factions send each other, calls `FindGoals` for
  `WarOnFaction`. It also reaches `FindGoals` for `TruceWithFaction`, through
  `FactionsGoToWar`, `FactionsGoToWarProgress` and `HasTruce`, and
  `WarOnFaction.ShouldDiscardGoal` takes the same path. `FindGoals` runs the discard checks only
  on goals of the type asked for, and the checks of these two types never draw. Checks of
  other goal types do draw; no path from the mod asks for one.
- **A body's rotation is drawn once and saved.** 490 of the 495 bodies in `TISpaceBodyTemplate.json` have no
  `rotationOffset_Deg`. The first read of `TISpaceBodyState.rotationOffset_Deg` draws one into
  `_rnd_rotationOffset_Deg`. `SpaceObjectController.Initialize` reads it for each body when it is put on the map, so the
  mod does not come first.

### How the random numbers were checked

In version 1.0.65, with the whole allowlist, from the repository root:

```sh
sed -n '/^[^#]/s/  #.*//p' contract/game-api-allowlist.txt |
  xargs -d '\n' .deps/il/bin/python tools/writes.py --wide --without "$LEFT_OUT" |
  grep '    draws '
```

It prints draws for `FindGoals` only. `LEFT_OUT` is this pattern on one line, without spaces:

```text
^TI(?!Mission)\w*Condition_(?!(bInHomeNation|efResourceValue|bNuclearWeaponsUsed|fCohesion|fDemocracy|fEducation|fInequality|fUnrest)\.)
|^TIMissionCondition_VictoryCondition\.
|^TIFactionState\.FindGoals$
|^(?!(LaunchProbe|FoundPlatform|FoundOutpost|TI\w*)Operation\.)\w*Operation\.
|^TISpaceBodyState\.get_rotationOffset_Deg$
```

What it leaves out, and why:

| Part | Reason |
|---|---|
| Conditions of traits, except those that the game's trait data uses | `tools/trait_conditions.py` checks the data |
| `TIMissionCondition_VictoryCondition` | the mod does not ask for the targets of such a mission |
| `FindGoals`, where another method calls it | the note on AI goals. `WarOnFaction.ShouldDiscardGoal` and `TruceWithFaction.ShouldDiscardGoal`, run alone with `--without 'FindGoals$'`, never draw |
| Operations, except probe, platform and outpost | the mod takes only these three from `OperationsManager.operationsLookup` |
| `rotationOffset_Deg` | the note on a body's rotation |

## Optional fields

- **Fields that the contract does not require** are left out of the file when they have no value.
  So the server can also read a file from a mod that does not know them. It lists in
  `unknown` what such a file cannot say (`server/src/older_files.rs`). It has no record to
  list a whole missing section in, so the tool that would show it says "Not known".
- **`query` has no table for `orgs` or `space_bodies`.** `get_councilors` returns the few orgs
  there are, and `get_space_bodies` chooses the bodies that matter.

## Limits of this evidence

- It comes from reading compiled code for one installed version of the game. A game
  update can change any row.
- Unity assets hold layouts and slider settings that the tools cannot read. A value set
  by code could be in a panel that is never visible, though none was found.
- `tools/writes.py` does not see a call that comes back from a library, such as `Equals`
  from a `Dictionary`.
