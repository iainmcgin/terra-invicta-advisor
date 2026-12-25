using System.Collections.Generic;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // What the odds sweep checks on every frame of the mission phase. It only looks at fields: the
    // game members that would give the same answers store values or raise events.
    internal static class OddsState
    {
        // What the missions in TIMissionTemplate.json cost, and the space resources: the chance to seize a hab
        // depends on whether those run short.
        private static readonly FactionResource[] Stocks =
        {
            FactionResource.Money, FactionResource.Influence, FactionResource.Operations, FactionResource.Boost,
            FactionResource.Water, FactionResource.Volatiles, FactionResource.Metals, FactionResource.NobleMetals,
            FactionResource.Fissiles, FactionResource.Antimatter, FactionResource.Exotics,
        };

        // The incomes that GetValidTargets and GetSuccessChance can refresh for the player's faction. The
        // target can be the player's own, and TIMissionModifier_AttackingForceSize asks for the attacker's
        // DailyHabBoostShortage, which reads all of TIResourcesCost.spaceResources. Nothing asks for Research,
        // Operations or Projects. Research could not be here: the game never marks it clean.
        private const int Totals =
            1 << (int)FactionResource.Money | 1 << (int)FactionResource.Influence | 1 << (int)FactionResource.Boost
            | 1 << (int)FactionResource.MissionControl | 1 << (int)FactionResource.Water
            | 1 << (int)FactionResource.Volatiles | 1 << (int)FactionResource.Metals
            | 1 << (int)FactionResource.NobleMetals | 1 << (int)FactionResource.Fissiles
            | 1 << (int)FactionResource.Antimatter | 1 << (int)FactionResource.Exotics;

        // Whether the game has refreshed the player's totals since they last changed. If it has not,
        // the first read raises FactionResourcesUpdated, and the mission screen then sets the spend
        // slider that the player is using back to 0. The game's top bar refreshes them. The screen gets
        // that event only for the player's faction, so the totals of others are not checked.
        public static bool IsUpToDate(TIFactionState player)
        {
            return (PrivateState.DirtyIncomesOf(player) & Totals) == 0 && !PrivateState.IsMissionControlUsageDirty(player);
        }

        // Everything that the player can change while the phase is open and that a sweep depends on.
        public static void Describe(TIFactionState player, Fingerprint state)
        {
            state.Add(PrivateState.DateNumber(GameStateManager.Time()));

            foreach (FactionResource resource in Stocks) state.Add(player.GetCurrentResourceAmount(resource));

            // An income that goes stale and is refreshed changes this twice, and then a new sweep starts.
            // One that stays stale changes it once. Nothing in a sweep makes an income stale.
            state.Add(PrivateState.DirtyIncomesOf(player) & Totals);
            // The stored values too: this does not run in a frame that the snapshot fills, and the top bar
            // can refresh a stale income in the meantime.
            for (var r = FactionResource.Money; r <= FactionResource.Exotics; r++)
            {
                if ((Totals & 1 << (int)r) != 0) state.Add(player.GetMonthlyIncome(r, true, true));
            }

            // Moving an officer changes it at once, and the targets of ControlSpaceAsset depend on it. The field
            // and its flag: GetMissionControlUsage would work it out again and raise an event.
            state.Add(player.missionControlUsage);
            state.Add(PrivateState.IsMissionControlUsageDirty(player) ? 1 : 0);

            List<TICouncilorState> councilors = player.councilors;
            state.Add(councilors.Count);
            for (int i = 0; i < councilors.Count; i++) Describe(councilors[i], state);
        }

        private static void Describe(TICouncilorState councilor, Fingerprint state)
        {
            state.Add((int)councilor.ID);
            state.Add((int)councilor.status);
            state.Add(IdOf(councilor.detainingFaction));
            state.Add(councilor.XP); // Spent on attributes and traits.

            TIMissionState mission = councilor.activeMission;
            state.Add(IdOf(mission));
            if (mission != null)
            {
                state.Add(IdOf(mission.target));
                state.Add(mission.resources);
            }

            List<TIOrgState> orgs = councilor.orgs;
            state.Add(orgs.Count);
            for (int i = 0; i < orgs.Count; i++) state.Add(IdOf(orgs[i]));
        }

        private static int IdOf(TIGameState state)
        {
            return state == null ? -1 : (int)state.ID;
        }
    }
}
