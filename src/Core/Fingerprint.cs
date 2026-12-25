using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // Says whether any of a list of numbers has changed since the last time. It runs on every frame,
    // so it keeps the numbers instead of building a text, and allocates only when the list grows.
    public sealed class Fingerprint
    {
        private readonly List<double> values = new List<double>();
        private int next;
        private bool changed; // Since the last End. A reading that failed half way has stored what it saw.

        // Start of a new reading.
        public void Begin()
        {
            next = 0;
        }

        public void Add(double value)
        {
            if (next == values.Count)
            {
                values.Add(value);
                changed = true;
            }
            else if (!values[next].Equals(value)) // Equals, because NaN != NaN.
            {
                values[next] = value;
                changed = true;
            }
            next++;
        }

        // End of the reading. True if it differs from the last one that ended, and for the first one.
        public bool End()
        {
            if (next < values.Count)
            {
                values.RemoveRange(next, values.Count - next);
                changed = true;
            }
            bool result = changed;
            changed = false;
            return result;
        }
    }
}
