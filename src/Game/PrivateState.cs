using System;
using System.Collections.Generic;
using System.Reflection;
using PavonisInteractive.TerraInvicta;
using PavonisInteractive.TerraInvicta.Tasks;

namespace TerraInvictaAdvisor
{
    // The only place that reads private fields of the game. It has them because every other way to
    // the same answers stores values or raises events. ApprovedReads in tests/Advisor.Tests/AssemblyRules.cs
    // lists each field with its reason, and the test needs each name as a constant right here.
    //
    // It answers questions and never hands out an object of the game that could be changed.
    //
    // A game update can remove a field. The lookup then gives null, so whatever asks about that field
    // fails, and the rest of the mod works. The worker gate cannot do without `factions` and the lambda:
    // both throw while the mod is being turned on, so that it stays off. Main logs MissingFields() before
    // that, because the log otherwise gets only the type and place of an exception, not the field.
    internal static class PrivateState
    {
        private const BindingFlags Hidden =
            BindingFlags.Instance | BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;

        // Before the lookups: static fields are set in this order.
        private static readonly List<string> Missing = new List<string>();

        private static readonly FieldInfo FleetNames = Found(typeof(TISpaceFleetState).GetField("displayNameByFaction", Hidden), "TISpaceFleetState.displayNameByFaction");
        private static readonly FieldInfo DirtyIncomes = Found(typeof(TIFactionState).GetField("dirtyResourcesTracker", Hidden), "TIFactionState.dirtyResourcesTracker");
        private static readonly FieldInfo UsageDirty = Found(typeof(TIFactionState).GetField("missionControlUsageDataDirty", Hidden), "TIFactionState.missionControlUsageDataDirty");
        private static readonly FieldInfo DateTimeNow = Found(typeof(TITimeState).GetField("currentDateTime", Hidden), "TITimeState.currentDateTime");
        private static readonly FieldInfo TimeState = Found(typeof(GameStateManager).GetField("time", Hidden), "GameStateManager.time");
        private static readonly FieldInfo AllFactions = Found(typeof(GameStateManager).GetField("factions", Hidden), "GameStateManager.factions");

        // The choices on some of the game's screens, which have no public way to ask for them.
        private static readonly FieldInfo Target = Found(typeof(CouncilorMissionCanvasController).GetField("currentTarget", Hidden), "CouncilorMissionCanvasController.currentTarget");
        private static readonly FieldInfo Spend = Found(typeof(CouncilorMissionCanvasController).GetField("resourcesSpend", Hidden), "CouncilorMissionCanvasController.resourcesSpend");
        private static readonly FieldInfo OpenMessage = Found(typeof(NotificationScreenController).GetField("currentItem", Hidden), "NotificationScreenController.currentItem");
        private static readonly FieldInfo ActiveMission = Found(typeof(NotificationScreenController).GetField("activeMission", Hidden), "NotificationScreenController.activeMission");
        private static readonly FieldInfo TheirTrade = Found(typeof(DiplomacyController).GetField("isThisAnAIOffer", Hidden), "DiplomacyController.isThisAnAIOffer");
        private static readonly FieldInfo ProjectEntry = Found(typeof(ResearchScreenController).GetField("selectedProjectEntry", Hidden), "ResearchScreenController.selectedProjectEntry");
        private static readonly FieldInfo TechEntry = Found(typeof(ResearchScreenController).GetField("selectedTechEntry", Hidden), "ResearchScreenController.selectedTechEntry");
        private static readonly FieldInfo TreeTech = Found(typeof(ResearchScreenController).GetField("cachedSelectedTech", Hidden), "ResearchScreenController.cachedSelectedTech");
        private static readonly FieldInfo ModulesToBuild = Found(typeof(HabitatsScreenController).GetField("showAvailableModules", Hidden), "HabitatsScreenController.showAvailableModules");

        // The compiler keeps each lambda of AICouncilorMissionPlanner.PlanMissions in a static field once
        // it has been used. The numbers can change with the game's version, and the field could then
        // belong to another method, so the lambda's own name is looked up too.
        private static readonly Type PlannerLambdas =
            Found(typeof(AICouncilorMissionPlanner).GetNestedType("<>c", Hidden), "AICouncilorMissionPlanner+<>c");
        private static readonly FieldInfo UsedLambda = Found(PlannerLambdas == null ? null
            : typeof(AICouncilorMissionPlanner).GetNestedType("<>c", Hidden).GetField("<>9__97_0", Hidden), "AICouncilorMissionPlanner+<>c.<>9__97_0");
        private static readonly MethodInfo LambdaCode = Found(PlannerLambdas == null ? null
            : typeof(AICouncilorMissionPlanner).GetNestedType("<>c", Hidden).GetMethod("<PlanMissions>b__97_0", Hidden), "AICouncilorMissionPlanner+<>c.<PlanMissions>b__97_0");

        // The names of the looked-up members that this version of the game does not have. Null: it has all.
        public static string MissingFields()
        {
            return Missing.Count == 0 ? null : string.Join(", ", Missing);
        }

        private static T Found<T>(T member, string name) where T : MemberInfo
        {
            if (ReferenceEquals(member, null)) Missing.Add(name);
            return member;
        }

        // False after a game update that removed the names. HasFleetName then fails for every fleet.
        public static bool KnowsFleetNames
        {
            get { return FleetNames != null; }
        }

        // Whether this faction has a name for the fleet.
        public static bool HasFleetName(TISpaceFleetState fleet, TIFactionState faction)
        {
            return ((Dictionary<TIFactionState, string>)FleetNames.GetValue(fleet)).ContainsKey(faction);
        }

        public static bool IsIncomeDirty(TIFactionState faction, FactionResource resource)
        {
            return ((TIDirtyResourcesTracker)DirtyIncomes.GetValue(faction)).IsResourceIncomeDirty(resource);
        }

        // IsIncomeDirty for all resources at once, as bit 1 << (int)resource. The odds sweep asks on every frame, and
        // FieldInfo.GetValue is the slow part.
        public static int DirtyIncomesOf(TIFactionState faction)
        {
            var tracker = (TIDirtyResourcesTracker)DirtyIncomes.GetValue(faction);
            int dirty = 0;
            for (var r = FactionResource.Money; r <= FactionResource.Exotics; r++)
            {
                if (tracker.IsResourceIncomeDirty(r)) dirty |= 1 << (int)r;
            }
            return dirty;
        }

        public static bool IsMissionControlUsageDirty(TIFactionState faction)
        {
            return (bool)UsageDirty.GetValue(faction);
        }

        // The game's date as the number yyyymmdd. TITimeState.Now returns a copy of the date, which
        // would be a new object on every frame.
        public static int DateNumber(TITimeState time)
        {
            var date = (TIDateTime)DateTimeNow.GetValue(time);
            return (date.year * 100 + date.month) * 100 + date.day;
        }

        // DateNumber of the game's present time, from fields only, so that it can be asked while a worker runs.
        // 0: no date.
        public static int StoredDateNumber()
        {
            var time = (TITimeState)TimeState.GetValue(null);
            return ReferenceEquals(time, null) ? 0 : DateNumber(time);
        }

        // The ID of the target chosen for the mission in the councilor panel. 0: none.
        public static int ChosenTarget(CouncilorMissionCanvasController panel)
        {
            var target = (TIGameState)Target.GetValue(panel);
            return ReferenceEquals(target, null) ? 0 : (int)target.ID;
        }

        // What the slider or the fixed cost of that mission comes to.
        public static float ChosenSpend(CouncilorMissionCanvasController panel)
        {
            return (float)Spend.GetValue(panel);
        }

        // Whether the list on the habs screen has the modules that can be built, not those that the hab has.
        public static bool ListsModulesToBuild(HabitatsScreenController habs)
        {
            return (bool)ModulesToBuild.GetValue(habs);
        }

        // The headline of the message in the alert box. The game keeps it after the box is closed.
        public static string OpenHeadline(NotificationScreenController messages)
        {
            var item = (NotificationQueueItem)OpenMessage.GetValue(messages);
            return item == null ? null : item.itemHeadline;
        }

        // The question in the alert box, if the message there is an event that asks for a choice. Null
        // for any other message.
        public static string OpenQuestion(NotificationScreenController messages)
        {
            var item = (NotificationQueueItem)OpenMessage.GetValue(messages);
            return item == null || !item.narrativeEventAlert ? null : item.itemDetail;
        }

        // The ID of the Contact mission that the diplomacy window is about. 0: none.
        public static int TradeMission(NotificationScreenController messages)
        {
            TIMissionState mission = messages.aiOffer ? messages.diploMission : (TIMissionState)ActiveMission.GetValue(messages);
            return ReferenceEquals(mission, null) ? 0 : (int)mission.ID;
        }

        // What the player paid for that mission. AbortMission pays back this same number. 0: none, or another faction's offer.
        public static float TradeMissionPrice(NotificationScreenController messages)
        {
            if (messages.aiOffer) return 0f;
            var mission = (TIMissionState)ActiveMission.GetValue(messages);
            return ReferenceEquals(mission, null) ? 0f : mission.resources;
        }

        // Whether the table still has the offer that the other faction made. For such an offer EvaluateTrade
        // enables the button before it looks at the value.
        public static bool IsTheirOffer(DiplomacyController window)
        {
            return (bool)TheirTrade.GetValue(window) && !window.touchedAIOffer;
        }

        // Data names. Null or empty: none.
        public static string ProjectToChoose(ResearchScreenController research)
        {
            return (string)ProjectEntry.GetValue(research);
        }

        public static string TechToChoose(ResearchScreenController research)
        {
            return (string)TechEntry.GetValue(research);
        }

        public static string TechInTree(ResearchScreenController research)
        {
            var tech = (TIGenericTechTemplate)TreeTech.GetValue(research);
            return tech == null ? null : tech.dataName;
        }

        // Not GameStateManager.AllFactions(), which fills this field when it is empty.
        public static Func<IReadOnlyList<TIFactionState>> Factions()
        {
            if (AllFactions == null) throw new MissingFieldException(typeof(GameStateManager).Name, "factions");
            return () => (TIFactionState[])AllFactions.GetValue(null);
        }

        // True until the game first plans missions in this process. It relies on the order in PlanMissions:
        // the lambda is used, and so stored in its field, before planningMissions is set and before
        // Task.Run starts the worker. Check that order again after a game update (tools/il.py dis, on
        // the MoveNext of PlanMissions): with another order the names can still match, and the gate
        // would be open while the worker already runs.
        public static Func<bool> NothingPlannedYet()
        {
            if (UsedLambda == null || LambdaCode == null) throw new MissingFieldException(typeof(AICouncilorMissionPlanner).Name, "<>9__97_0");
            return () => UsedLambda.GetValue(null) == null;
        }
    }
}
