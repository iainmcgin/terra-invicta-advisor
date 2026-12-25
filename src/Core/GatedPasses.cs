using System;

namespace TerraInvictaAdvisor.Core
{
    // One gate in front of every pass. A pass that is running when the gate closes is dropped: what
    // it has read so far can be out of date by the time the gate opens.
    public sealed class GatedPasses
    {
        private readonly Func<bool> isOpen;
        private readonly Action run;
        private readonly Action abandon;
        private readonly Func<double> clockMs;
        private readonly double stuckMs;
        private readonly Action onStuck;

        private double? closedSinceMs;

        // `onStuck` is called once each time the gate has been closed for `stuckMs` without a break.
        public GatedPasses(Func<bool> isOpen, Action run, Action abandon, Func<double> clockMs, double stuckMs, Action onStuck)
        {
            this.clockMs = clockMs;
            this.stuckMs = stuckMs;
            this.onStuck = onStuck;
            this.isOpen = isOpen;
            this.run = run;
            this.abandon = abandon;
        }

        // The gate has been closed for so long that it may never open again. It can stay closed for
        // good, and without a sign the player would take old files for a working mod.
        public bool IsStuck { get; private set; }

        public void Tick()
        {
            bool open;
            try
            {
                open = isOpen();
            }
            catch (Exception)
            {
                open = false;
            }

            if (open)
            {
                closedSinceMs = null;
                IsStuck = false;
                run();
            }
            else
            {
                abandon();
                NoteClosed();
            }
        }

        private void NoteClosed()
        {
            double now = clockMs();
            if (!closedSinceMs.HasValue) closedSinceMs = now;
            if (IsStuck || now - closedSinceMs.Value < stuckMs) return;
            IsStuck = true;
            onStuck();
        }
    }
}
