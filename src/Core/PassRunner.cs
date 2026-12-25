using System;
using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // Spreads a pass over frames: one item per MoveNext, within a time budget.
    public sealed class PassRunner
    {
        private readonly Func<double> clockMs;
        private readonly double intervalMs;
        private readonly double failureWaitMs;

        private IEnumerator<object> pass;
        private object passIdentity;
        private double notBeforeMs = double.NegativeInfinity;
        private double lastReadingMs;
        private bool clockFailed;

        public PassRunner(Func<double> clockMs, double budgetMs, double intervalMs)
            : this(clockMs, budgetMs, intervalMs, intervalMs)
        {
        }

        // `intervalMs` is the wait after a pass that completes, `failureWaitMs` after one that fails.
        public PassRunner(Func<double> clockMs, double budgetMs, double intervalMs, double failureWaitMs)
        {
            this.clockMs = clockMs;
            this.intervalMs = intervalMs;
            this.failureWaitMs = failureWaitMs;
            BudgetMs = budgetMs;
        }

        public double BudgetMs { get; set; }

        public double LastTickMs { get; private set; }

        // While `ready` is false the pass keeps its place and takes no step. Null: always ready.
        public void Tick(Func<object> identity, Func<IEnumerator<object>> start, Action onComplete, Action<Exception> onError,
            Func<bool> ready = null)
        {
            LastTickMs = 0;
            if (BudgetMs <= 0) return;

            double began = Now(onError);
            if (clockFailed) return;

            Run(began, identity, start, onComplete, onError, ready);
            LastTickMs = Now(onError) - began;
        }

        // Drops the pass in progress. The next Tick can start another at once.
        public void Abandon(Action<Exception> onError)
        {
            LastTickMs = 0;
            Discard(onError);
        }

        private void Run(double began, Func<object> identity, Func<IEnumerator<object>> start, Action onComplete,
            Action<Exception> onError, Func<bool> ready)
        {
            object current;
            try
            {
                current = identity();
                if (pass != null && !passIdentity.Equals(current)) Discard(onError);
            }
            catch (Exception e)
            {
                // While backing off (no pass exists then), a broken identity would otherwise report every frame.
                if (began >= notBeforeMs) Fail(e, onError);
                return;
            }

            if (current == null || (pass == null && began < notBeforeMs)) return;

            try
            {
                if (ready != null && !ready()) return;
            }
            catch (Exception e)
            {
                Fail(e, onError);
                return;
            }

            Advance(current, began, start, onComplete, onError);
        }

        private void Advance(object current, double began, Func<IEnumerator<object>> start, Action onComplete, Action<Exception> onError)
        {
            try
            {
                if (pass == null)
                {
                    pass = start();
                    if (pass == null) throw new InvalidOperationException("The pass did not start: no iterator.");
                    passIdentity = current;
                }

                do
                {
                    if (!pass.MoveNext())
                    {
                        Discard(onError);
                        Wait(intervalMs, onError);
                        onComplete();
                        return;
                    }
                }
                while (Now(onError) - began < BudgetMs && !clockFailed);
            }
            catch (Exception e)
            {
                Fail(e, onError);
            }
        }

        private void Fail(Exception error, Action<Exception> onError)
        {
            Discard(onError);
            Wait(failureWaitMs, onError);
            Report(error, onError);
        }

        private void Wait(double ms, Action<Exception> onError)
        {
            notBeforeMs = Now(onError) + ms;
        }

        // Never throws. A failed clock gives its last good reading, and is reported once until it works again.
        private double Now(Action<Exception> onError)
        {
            try
            {
                lastReadingMs = clockMs();
                clockFailed = false;
            }
            catch (Exception e)
            {
                bool reported = clockFailed;
                clockFailed = true;
                if (!reported) Report(e, onError);
            }
            return lastReadingMs;
        }

        private void Discard(Action<Exception> onError)
        {
            IEnumerator<object> old = pass;
            pass = null;
            passIdentity = null;
            if (old == null) return;
            try
            {
                old.Dispose();
            }
            catch (Exception e)
            {
                Report(e, onError);
            }
        }

        private static void Report(Exception error, Action<Exception> onError)
        {
            try
            {
                onError(error);
            }
            catch (Exception)
            {
                // There is nowhere left to report this, and it must not reach the game.
            }
        }
    }
}
