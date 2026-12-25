using System;
using System.Collections.Generic;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // Runs the odds sweeps in the time that the snapshot leaves of each frame.
    internal sealed class OddsPass
    {
        // Both chosen, not measured or the game's. A player who changes several things in a row pays for one sweep,
        // and a sweep that fails each time does not fill every frame.
        private const double SettleMs = 3000;
        private const double FailureWaitMs = 30000;

        private readonly PassRunner runner;
        private readonly OddsSchedule schedule = new OddsSchedule(SettleMs);
        private readonly Fingerprint state = new Fingerprint();
        private readonly Func<double> clockMs;
        private readonly StepTimes times;
        private readonly Func<object> campaign;
        private readonly Action<OddsDoc> write;
        private readonly Action<Exception> noteFailure;

        // Kept, because passing the methods themselves would allocate delegates on every frame.
        private readonly Func<object> identity;
        private readonly Func<IEnumerator<object>> start;
        private readonly Action done;
        private readonly Func<bool> ready;

        private OddsDoc odds; // The sweep in progress.

        // `campaign` returns null outside a campaign. `write` takes over the document.
        public OddsPass(Func<double> clockMs, StepTimes times, Func<object> campaign, Action<OddsDoc> write,
            Action<Exception> noteFailure)
        {
            runner = new PassRunner(clockMs, 0, 0, FailureWaitMs);
            this.clockMs = clockMs;
            this.times = times;
            this.campaign = campaign;
            this.write = write;
            this.noteFailure = noteFailure;
            identity = SweepIdentity;
            start = Start;
            done = Done;
            ready = IsReady;
        }

        // 0 when the sweep took no step.
        public double LastTickMs
        {
            get { return runner.LastTickMs; }
        }

        // With no time left it does nothing.
        public void Tick(double budgetMs)
        {
            runner.BudgetMs = budgetMs;
            runner.Tick(identity, start, done, noteFailure, ready);
        }

        public void Abandon()
        {
            runner.Abandon(noteFailure);
            schedule.Restart(); // The game can have changed what a finished sweep says, too.
            odds = null;
        }

        // The runner calls this on every frame before it takes a step. Only the main thread changes
        // the game, so no step can see a state that this has not compared.
        private object SweepIdentity()
        {
            object current = campaign();
            bool missionPhase = current != null && TIMissionPhaseState.InMissionPhase();
            bool changed = false;
            if (missionPhase)
            {
                state.Begin();
                OddsState.Describe(GameControl.control.activePlayer, state);
                changed = state.End();
            }
            return schedule.Due(current, missionPhase, changed, clockMs());
        }

        // Once per frame is enough: no step makes a total out of date or opens a window.
        //
        // The trade window listens for the income changes of every faction. A step that refreshes the
        // income of a rival would then count as the player touching the offer, and an offer from a
        // rival can lose its "accept" button. PromptFactionContactMakeOffer stays in the list until the
        // window closes. The game does not plan missions while any prompt of that list is open, so in an
        // ordinary mission phase there is none.
        private bool IsReady()
        {
            return OddsState.IsUpToDate(GameControl.control.activePlayer)
                && !TIPromptQueueState.ActivePlayerHasSaveBlockingPrompt();
        }

        private IEnumerator<object> Start()
        {
            odds = new OddsDoc { Session = Main.Session, GameDate = Collectors.CurrentDate() };
            return times.Watch("odds step", OddsSource.Sweep(GameControl.control.activePlayer, odds, noteFailure));
        }

        private void Done()
        {
            schedule.Done();
            OddsDoc finished = odds;
            odds = null;
            write(finished);
        }
    }
}
