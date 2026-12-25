using System;
using System.Globalization;

namespace TerraInvictaAdvisor.Core
{
    // Tells campaigns apart, over all their saves and sessions.
    public static class CampaignId
    {
        // `started` is the moment on the player's clock when the campaign was made, to the millisecond. The
        // game sets it once and keeps it in every save, and shows it nowhere, so only a hash of it is
        // written. Null when the save has none.
        public static string Of(DateTime started)
        {
            return started == DateTime.MinValue ? null : Hash("campaign " + started.Ticks.ToString(CultureInfo.InvariantCulture));
        }

        // FNV-1a with 64 bits, for ASCII. Not a secret: it only has to be the same each time and rarely
        // the same for two campaigns.
        internal static string Hash(string text)
        {
            ulong hash = 14695981039346656037;
            foreach (char c in text) hash = unchecked((hash ^ c) * 1099511628211);
            return hash.ToString("x16", CultureInfo.InvariantCulture);
        }
    }
}
