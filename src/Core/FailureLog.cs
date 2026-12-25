using System;
using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // Passes each distinct failure on once: one that repeats would otherwise fill the log.
    public sealed class FailureLog
    {
        private readonly HashSet<string> seen = new HashSet<string>();
        private readonly Action<string> write;

        public FailureLog(Action<string> write)
        {
            this.write = write;
        }

        public void Add(string failure)
        {
            if (seen.Add(failure)) write(failure);
        }

        // Type and place only: a message from inside the game could quote something hidden.
        public void Add(string what, Exception e)
        {
            string failure = what;
            for (Exception cause = e; cause != null; cause = cause.InnerException)
            {
                failure += (cause == e ? ": " : "\ncaused by ") + cause.GetType().FullName + "\n" + cause.StackTrace;
            }
            Add(failure);
        }
    }
}
