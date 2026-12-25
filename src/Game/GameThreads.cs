using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // The game runs AICouncilorMissionPlanner.PlanMissionsTask with Task.Run, during the player's
    // turn, and it fills the same unlocked caches as our reads. Nothing else that the game runs off
    // the main thread uses game state while a campaign is loaded.
    //
    // <PlanMissions>.MoveNext sets TIFactionState.planningMissions in the same call that starts the
    // task. RunSelectedPlayerActions clears it, on the main thread, once the task has completed.
    // Between two factions it is false, and then no task runs.
    internal static class GameThreads
    {
        public static WorkerGate<TIFactionState> CreateGate()
        {
            return new WorkerGate<TIFactionState>(PrivateState.Factions(), faction => faction.planningMissions);
        }
    }
}
