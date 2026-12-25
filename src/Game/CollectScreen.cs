using System;
using System.Collections.Generic;
using System.Linq;
using ModelShark;
using PavonisInteractive.TerraInvicta;
using PavonisInteractive.TerraInvicta.Systems.GameTime;
using PavonisInteractive.TerraInvicta.Systems.UI;
using TerraInvictaAdvisor.Core;
using UnityEngine;

namespace TerraInvictaAdvisor
{
    // What the player has open and has selected, for screen.dat. docs/visibility.md, "Screen file", gives
    // the members. It only reads what the game's own screens have stored: nothing here opens, refreshes,
    // selects or checks anything.
    //
    // The game keeps most selections after their panel is closed or hidden, so each is read only while its
    // panel or screen is open.
    internal static partial class Collectors
    {
        internal static IEnumerator<object> Screen(TIFactionState player, ScreenDoc doc, TradeWatch trades, StepTimes times)
        {
            IEnumerator<object> moment = times.Watch("screen", OneMoment(player, doc, trades));
            while (moment.MoveNext()) yield return null;
            if (doc.Trade == null) yield break;
            // Only the orgs in a trade take more steps, once for each opened window: they do not change while it
            // is open.
            IEnumerator<object> offers = times.Watch("trade offers", trades.Offers(player, doc));
            while (Reads.Moves(offers, "what can be traded", () => doc.Trade.Offers = null, doc.Errors, Main.LogFailure))
            {
                yield return null;
            }
        }

        // One step, so that all of it is from one moment. It reads some twenty fields, and the missions of the
        // player's few councilors.
        private static IEnumerator<object> OneMoment(TIFactionState player, ScreenDoc doc, TradeWatch trades)
        {
            CanvasManager canvases = GameControl.canvasStack;
            ReadTime(doc);
            Part("the open screen", () => ReadScreen(player, canvases, doc), doc);
            Part("the selection on the map", () =>
            {
                // A full screen only hides the panels of the map. What was selected there stays selected.
                if (doc.Screen != "map") return;
                doc.OwnPanel = Describe(player, GeneralControlsController.UISelectedAssetState);
                doc.DetailPanel = Describe(player, GeneralControlsController.UIOtherSelectedState);
            }, doc);
            Part("the open messages", () => ReadDialogs(canvases, doc), doc);
            Part("the choice that is open", () => ReadChoice(doc), doc);
            Part("the trade that is open", () => doc.Trade = trades.Look(player), doc);
            Part("the missions being assigned", () => ReadMissions(player, canvases, doc), doc);
            yield break;
        }

        // A part that fails is missing, and the others are still written. `what` is general: the
        // reason could name something hidden.
        private static void Part(string what, Action read, ScreenDoc doc)
        {
            try
            {
                read();
            }
            catch (Exception e)
            {
                Reads.ReportOnce(what + " could not be read", doc.Errors);
                Main.LogFailure(what + " could not be read", e);
            }
        }

        private static void ReadTime(ScreenDoc doc)
        {
            Part("the speed of the game", () =>
            {
                GameTimeManager time = GameTimeManager.Singleton;
                bool paused = time.Paused;
                doc.WaitingForAnswer = time.isBlockedByPrompt;
                doc.Speed = paused ? null : JsonText.Clean(time.CurrentSpeedSetting.description);
                doc.Paused = paused;
            }, doc);
        }

        private static void ReadScreen(TIFactionState player, CanvasManager canvases, ScreenDoc doc)
        {
            IInfoScreen open = canvases.ActiveInfoScreen;
            if (open == null)
            {
                doc.Screen = TIGlobalValuesState.isSpaceCombatEnabled ? "space_combat"
                    : canvases.PrecombatControllerCanvas.Visible() ? "before_combat" : "map";
                if (doc.Screen == "map") ReadNationPanel(canvases, doc);
                return;
            }

            var council = open as CouncilGridController;
            var habs = open as HabitatsScreenController;
            var fleets = open as FleetsScreenController;
            var intel = open as IntelScreenController;
            var research = open as ResearchScreenController;
            if (council != null) ReadCouncil(player, council, doc);
            else if (habs != null) ReadHabs(player, habs, doc);
            else if (fleets != null) ReadFleets(player, fleets, doc);
            else if (intel != null) ReadIntel(intel, doc);
            else if (research != null) ReadResearch(player, research, doc);
            // It has no selected nation. The fields for rows that are opened are never filled in 1.0.65.
            else if (open is NationsScreenController) doc.Screen = "nations";
            else if (open is ObjectivesScreenController) doc.Screen = "objectives";
        }

        private static void ReadNationPanel(CanvasManager canvases, ScreenDoc doc)
        {
            var panel = canvases.NationInfo as NationInfoController;
            if (panel == null || !canvases.NationInfo.Visible() || !panel.nationPanelCanvas.enabled) return;
            TabbedPaneController tab = panel.nationTabManager.activeTab;
            doc.Tab = Same(tab, panel.prioritiesTabController) ? "nation_priorities"
                : Same(tab, panel.policiesTabController) ? "nation_policies"
                : Same(tab, panel.relationsTabController) ? "nation_relations"
                : Same(tab, panel.regionsTabController) ? "nation_regions"
                : Same(tab, panel.armiesTabController) ? "nation_armies"
                : Same(tab, panel.councilorsTabController) ? "nation_councilors" : null;
        }

        private static void ReadCouncil(TIFactionState player, CouncilGridController council, ScreenDoc doc)
        {
            doc.Screen = "council";
            TabbedPaneController tab = council.councilTabsManager.activeTab;
            doc.Tab = Same(tab, council.councilGridTabController) ? "councilors"
                : Same(tab, council.recruitTabController) ? "recruitment"
                : Same(tab, council.orgManagementTabController) ? "orgs"
                : Same(tab, council.ledgerTabController) ? "ledger"
                : Same(tab, council.calendarTabController) ? "calendar" : null;

            if (council.councilorSingleCanvas.enabled) Choose(Describe(player, council.currentCouncilor), doc);
            if (doc.Tab == "recruitment" && council.candidateDetailCanvas.enabled && council.selectedCandidate != null)
            {
                // Not listed anywhere else in the export, so without an ID.
                Choose(new Shown { Kind = "candidate", Name = JsonText.Clean(council.selectedCandidate.displayName) }, doc);
            }
            if (council.infoMyOrgInfoPanel.activeInHierarchy) ChooseOrg(player, council.selectedOrgTop, doc);
            if (council.infoEquipInfoPanel.activeInHierarchy) ChooseOrg(player, council.selectedOrgBottom, doc);
        }

        private static void ChooseOrg(TIFactionState player, OrgItemView view, ScreenDoc doc)
        {
            if (view == null) return;
            Choose(Describe(player, view.GetOrg()), doc);
        }

        private static void ReadHabs(TIFactionState player, HabitatsScreenController habs, ScreenDoc doc)
        {
            doc.Screen = "habs";
            TIHabState hab = habs.habToDisplay;
            Shown shown = Describe(player, hab);
            Choose(shown, doc);
            // The modules of a hab that is out of sight are not for the file, whatever the screen still holds.
            if (shown == null || !hab.VisibleToFaction(player)) return;

            // The module in the list of those that can be built. The game forgets it only when it can no
            // longer be built there, so it counts only while that list is open.
            TIHabModuleTemplate planned = habs.IsManaging() && PrivateState.ListsModulesToBuild(habs) ? habs.prospectiveModule : null;
            if (planned != null)
            {
                Choose(new Shown { Kind = "module_to_build", Name = JsonText.Clean(planned.displayName), DataName = planned.dataName }, doc);
            }

            // The cell that is selected in the plan of the hab, empty or not.
            HabGridCell cell = habs.selectedModule;
            if (cell == null || cell.isEmpty || cell.habModule == null) return;
            Choose(Describe(player, cell.habModule), doc);
        }

        private static void ReadFleets(TIFactionState player, FleetsScreenController fleets, ScreenDoc doc)
        {
            doc.Screen = "fleets";
            TabbedPaneController tab = fleets.tabbedPaneManager.activeTab;
            doc.Tab = Same(tab, fleets.fleetsListTab) ? "fleets"
                : Same(tab, fleets.classListTab) ? "ship_designs"
                : Same(tab, fleets.shipDetailTab) ? "ship"
                : Same(tab, fleets.shipDesignerTab) ? "designer"
                : Same(tab, fleets.constructionTab) ? "construction" : null;

            if (doc.Tab == "ship") Choose(Describe(player, fleets.selectedShip), doc);
            if (doc.Tab == "construction" && fleets.constructionManagerSelectedDesign != null)
            {
                Choose(new Shown { Kind = "ship_design", Name = JsonText.Clean(fleets.constructionManagerSelectedDesign.fullClassName) }, doc);
            }
        }

        private static void ReadIntel(IntelScreenController intel, ScreenDoc doc)
        {
            doc.Screen = "intel";
            TabbedPaneController tab = intel.tabManager.activeTab;
            doc.Tab = Same(tab, intel.factionTab) ? "factions"
                : Same(tab, intel.globalTab) ? "global"
                : Same(tab, intel.alienTab) ? "aliens"
                : Same(tab, intel.spaceBodyTab) ? "space_bodies"
                : Same(tab, intel.habSiteTab) ? "hab_sites"
                : Same(tab, intel.transferTab) ? "transfers" : null;
        }

        private static void ReadResearch(TIFactionState player, ResearchScreenController research, ScreenDoc doc)
        {
            doc.Screen = "research";
            TabbedPaneController tab = research.tabbedPaneManager.activeTab;
            doc.Tab = Same(tab, research.researchTab) ? "research"
                : Same(tab, research.techTreeTab) ? "tech_tree" : null;

            string chosen = ChosenIn(research, doc.Tab == "tech_tree");
            if (string.IsNullOrEmpty(chosen)) return;

            var tech = TemplateManager.Find<TIGenericTechTemplate>(chosen, true);
            var project = tech as TIProjectTemplate;
            if (tech == null || (project != null && project.ShouldHide(player))) return;
            Choose(new Shown { Kind = project == null ? "tech" : "project", Name = JsonText.Clean(tech.displayName), DataName = chosen }, doc);
        }

        // The data name of the tech or project that is selected in the tree, or in the list that is open.
        private static string ChosenIn(ResearchScreenController research, bool showsTree)
        {
            if (showsTree) return research.selectedTechPanelObject.activeInHierarchy ? PrivateState.TechInTree(research) : null;
            if (research.selectProjectOverlay.enabled) return PrivateState.ProjectToChoose(research);
            return research.selectTechOverlay.enabled ? PrivateState.TechToChoose(research) : null;
        }

        private static void ReadDialogs(CanvasManager canvases, ScreenDoc doc)
        {
            NotificationScreenController messages = NotificationScreenController.singleton;
            // As the game itself asks whether a message is open, before it shows the next one.
            if (messages != null)
            {
                if (messages.singleAlertBox.activeSelf) AddDialog("message", JsonText.Clean(PrivateState.OpenHeadline(messages)), doc);
                if (messages.masterPolicyPanelObject.activeSelf) AddDialog("choose_policy", null, doc);
                if (messages.responsePanelObject.activeSelf) AddDialog("policy_request", null, doc);
                if (messages.callAllyResponseObject.activeSelf) AddDialog("call_to_war", null, doc);
                if (messages.missionTargetingUIObject.activeSelf) AddDialog("choose_target", null, doc);
                if (messages.removeArmiesPromptObject.activeSelf) AddDialog("remove_armies", null, doc);
                if (messages.factionDiplomacyGreetingUIObject.activeSelf || messages.factionDiplomacyTradeUIObject.activeSelf)
                {
                    AddDialog("diplomacy", null, doc);
                }
                if (messages.summaryLogReportObject.activeSelf) AddDialog("mission_report", null, doc);
            }
            if (canvases.Codex.Visible()) AddDialog("codex", null, doc);
            if (canvases.OptionsScreen.Visible()) AddDialog("main_menu", null, doc);
        }

        // An event that asks for a choice. Only the texts that its window already has: the methods behind them
        // value the options again, and the tooltip hides from some factions what they would tell.
        private static void ReadChoice(ScreenDoc doc)
        {
            NotificationScreenController messages = NotificationScreenController.singleton;
            if (messages == null || !messages.singleAlertBox.activeSelf || !messages.narrativeEventButtonsPanel.activeSelf) return;
            string question = TextOf(PrivateState.OpenQuestion(messages));
            if (question == null) return;

            var choice = new Choice { Text = question };
            // The game enables the buttons and this flag after the same short delay. Until then no button can
            // be pressed, which says nothing about the option.
            bool ready = TIInputManager.receivingInputForNarrativeHotkeys;
            for (int i = 0; i < messages.optionButtons.Length; i++)
            {
                if (!messages.optionButtons[i].gameObject.activeSelf) continue;
                choice.Options.Add(new ChoiceOption
                {
                    Label = TextOf(messages.optionButtonText[i].text) ?? "",
                    Detail = TooltipOf(messages.optionButtonDetail[i]),
                    Available = ready ? (bool?)messages.optionButtons[i].interactable : null,
                });
            }
            doc.Choice = choice;
        }

        // The field that NotificationScreenController.FillOutOptionButtons sets.
        private static string TooltipOf(TooltipTrigger tooltip)
        {
            if (tooltip.parameterizedTextFields == null) return null;
            foreach (ParameterizedTextField field in tooltip.parameterizedTextFields)
            {
                if (field.name == "BodyText") return TextOf(field.value);
            }
            return null;
        }

        internal static string TextOf(string shown)
        {
            string text = ScreenValues.OneLine(JsonText.Clean(shown));
            return string.IsNullOrEmpty(text) ? null : text;
        }

        private static void AddDialog(string kind, string title, ScreenDoc doc)
        {
            doc.Dialogs.Add(new Dialog { Kind = kind, Title = string.IsNullOrEmpty(title) ? null : ScreenValues.OneLine(title) });
        }

        private static void ReadMissions(TIFactionState player, CanvasManager canvases, ScreenDoc doc)
        {
            if (!TIMissionPhaseState.InMissionPhase()) return;
            doc.MissionPhase = GameStateManager.MissionPhase().factionsSignallingComplete.Contains(player) ? "confirmed" : "assigning";

            // Only the player's own: what others are assigned stays hidden during the phase.
            foreach (TICouncilorState councilor in player.councilors.ToArray())
            {
                if (!councilor.active || councilor.faction != player) continue;
                TIMissionState mission = councilor.activeMission;
                if (mission == null) doc.WithoutMission.Add(CouncilorRef(player, councilor));
                else doc.AssignedMissions.Add(MissionOf(player, councilor, mission.missionTemplate, mission.target, mission.resources));
            }

            // The councilor panel's choice of mission. It ends when the mission is confirmed or cancelled.
            var choosing = GeneralControlsController.UITargetingMode as TIMissionTargeting;
            var own = GeneralControlsController.UISelectedAssetState as TICouncilorState;
            var panel = canvases.CouncilorMissionController as CouncilorMissionCanvasController;
            if (choosing == null || choosing.missionTemplate == null || own == null || own.faction != player || panel == null) return;
            // The panel's own target: with a mission chosen by a click on its target, the other one can differ.
            int target = PrivateState.ChosenTarget(panel);
            doc.MissionBeingAssigned = MissionOf(player, own, choosing.missionTemplate,
                target == 0 ? null : GameStateManager.FindGameState<TIGameState>(new GameStateID(target), true),
                PrivateState.ChosenSpend(panel));
        }

        private static AssignedMission MissionOf(TIFactionState player, TICouncilorState councilor, TIMissionTemplate mission,
            TIGameState target, float spend)
        {
            bool costs = mission.hasCost;
            return new AssignedMission
            {
                Councilor = CouncilorRef(player, councilor),
                Mission = mission.dataName,
                MissionName = JsonText.Clean(mission.displayName),
                Target = Describe(player, target),
                Resource = costs ? mission.cost.resourceType.ToString() : null,
                Spend = costs ? (double?)spend : null,
            };
        }

        private static void Choose(Shown shown, ScreenDoc doc)
        {
            if (shown != null) doc.Chosen.Add(shown);
        }

        // Not ==, which for objects of Unity also asks whether they still exist.
        private static bool Same(TabbedPaneController a, TabbedPaneController b)
        {
            return ReferenceEquals(a, b);
        }

        // Null for nothing. Names, IDs and conditions are those of the snapshot, or of odds.dat for what the
        // snapshot does not list.
        private static Shown Describe(TIFactionState player, TIGameState state)
        {
            if (!TIGameState.Valid(state)) return null;

            var councilor = state as TICouncilorState;
            if (councilor != null)
            {
                Ref known = Reads.OrNull(() => CouncilorRef(player, councilor));
                return known != null && known.Name != null
                    ? new Shown { Kind = "councilor", Id = known.Id, Name = known.Name }
                    : new Shown { Kind = "councilor", Name = UnidentifiedCouncilors.NameAt(Reads.OrNull(() => PlaceOf(player, councilor))) };
            }

            string kind = KindOf(state);
            if (kind == null) return new Shown { Kind = "other", Name = Unknown };
            if (!Reads.Holds(() => InSight(player, state))) return new Shown { Kind = kind, Name = Unknown };

            var module = state as TIHabModuleState;
            if (module != null)
            {
                return new Shown { Kind = kind, Name = JsonText.Clean(module.moduleTemplate.displayName), DataName = module.moduleTemplate.dataName };
            }

            // For these the odds give the place too, and the snapshot only the name.
            bool byName = state is TIHabState || state is TISpaceFleetState || state is TISpaceShipState;
            Ref target = byName ? new Ref { Id = (int)state.ID, Name = NameFor(player, state) ?? Unknown } : TargetRef(player, state);
            bool listed = kind != "army" && kind != "orbit" && kind != "lagrange_point" && kind != "ship";
            return new Shown
            {
                Kind = kind,
                Id = listed ? (int?)target.Id : null,
                Name = target.Name,
                Nation = state is TIRegionState || state is TIControlPoint || state is TIRegionEntityState
                    ? Reads.OrNull(() => new Ref { Id = (int)state.ref_nation.ID, Name = JsonText.Clean(state.ref_nation.displayName) }) : null,
            };
        }

        private static string KindOf(TIGameState state)
        {
            return state is TINationState ? "nation"
                : state is TIRegionState ? "region"
                : state is TIControlPoint ? "control_point"
                : state is TIArmyState ? "army"
                : state is TIHabState ? "hab"
                : state is TIHabModuleState ? "hab_module"
                : state is TIHabSiteState ? "hab_site"
                : state is TISpaceFleetState ? "fleet"
                : state is TISpaceShipState ? "ship"
                : state is TISpaceBodyState ? "space_body"
                : state is TILagrangePointState ? "lagrange_point"
                : state is TIOrbitState ? "orbit"
                : state is TIOrgState ? "org"
                : state is TIFactionState ? "faction"
                : state is TIRegionAlienEntityState ? "alien_site"
                : state is TIRegionSpaceFacilityState ? "space_facility" : null;
        }

        // A panel can stay open after its hab, fleet or site is out of sight.
        private static bool InSight(TIFactionState player, TIGameState state)
        {
            var hab = state as TIHabState;
            if (hab != null) return hab.VisibleToFaction(player);
            var module = state as TIHabModuleState;
            if (module != null) return module.moduleTemplate != null && module.hab.VisibleToFaction(player);
            var ship = state as TISpaceShipState;
            if (ship != null) return ship.faction == player; // The snapshot names no ship of others.
            var fleet = state as TISpaceFleetState;
            if (fleet != null) return fleet.VisibleToFaction(player);
            var site = state as TIRegionAlienEntityState;
            return site == null || site.VisibleToFaction(player);
        }
    }
}
