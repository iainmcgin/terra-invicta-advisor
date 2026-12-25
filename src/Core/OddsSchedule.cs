namespace TerraInvictaAdvisor.Core
{
    // Says when an odds sweep is due: in the mission phase, for each state of what the sweep depends
    // on, once that has stayed the same for a while. The game shows chances only in that phase.
    public sealed class OddsSchedule
    {
        private readonly double settleMs;

        private object campaign;
        private bool waiting;
        private double changedMs;
        private object due;

        public OddsSchedule(double settleMs)
        {
            this.settleMs = settleMs;
        }

        // The identity of the sweep that should be running, the same object until something changes.
        // Null when none should: PassRunner then discards one in progress. Pass `changed` on every
        // frame: a change that is missed here leaves a wrong sweep marked as complete.
        public object Due(object campaignNow, bool missionPhase, bool changed, double nowMs)
        {
            if (campaignNow == null || !missionPhase)
            {
                Restart();
            }
            else if (changed || !ReferenceEquals(campaign, campaignNow))
            {
                campaign = campaignNow;
                waiting = true;
                changedMs = nowMs;
                due = null;
            }
            else if (waiting && nowMs - changedMs >= settleMs)
            {
                waiting = false;
                due = new object();
            }
            return due;
        }

        // For a time in which changes could not be seen: whatever was swept before counts as changed.
        // The wait starts at the next Due, so several such times in a row lead to one sweep.
        public void Restart()
        {
            campaign = null;
            waiting = false;
            due = null;
        }

        // The sweep that was due has finished.
        public void Done()
        {
            due = null;
        }
    }
}
