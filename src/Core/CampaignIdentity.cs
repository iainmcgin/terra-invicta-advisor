using System;
using System.Globalization;

namespace TerraInvictaAdvisor.Core
{
    // Says which campaign and faction a pass is about: the same object for as long as neither changes.
    public sealed class CampaignIdentity
    {
        // Weak: while the gate is closed nothing calls For, and WorkerGate can wait for an unloaded
        // campaign to be collected.
        private readonly WeakReference campaign = new WeakReference(null);
        private readonly WeakReference faction = new WeakReference(null);
        private object current;

        private bool sawUnloaded; // In the frame before.
        private string loadDate; // Of the load that has no session yet.

        // New with each identity. Null when there is none.
        public string Session { get; private set; }

        // The game's date when the campaign of this session was loaded or made. Null when that was not seen:
        // the first date after it could be later, and the server would then keep records of a future that the
        // player has left.
        public string StartDate { get; private set; }

        // Call on every frame, before For, also while nothing else may be read. `date` gives yyyymmdd or 0. It is
        // asked in the first frame after a load, when no time has passed yet, because the session can begin
        // much later.
        public void Watch(bool loaded, Func<int> date)
        {
            if (!loaded) loadDate = null;
            else if (sawUnloaded) loadDate = Written(date);
            sawUnloaded = !loaded;
        }

        // Before a time without calls of Watch. The session stays: if the same campaign is still there
        // afterwards, it is the same load.
        public void StopWatching()
        {
            sawUnloaded = false;
            loadDate = null;
        }

        private static string Written(Func<int> date)
        {
            try
            {
                int number = date();
                return number <= 0 ? null : string.Format(CultureInfo.InvariantCulture, "{0:D4}-{1:D2}-{2:D2}",
                    number / 10000, number / 100 % 100, number % 100);
            }
            catch (Exception)
            {
                return null; // The session then has no date, which the server can read.
            }
        }

        // Null unless both are given. Compares references, because loading a save makes new objects
        // that can be equal to the old ones.
        public object For(object campaignNow, object factionNow)
        {
            if (campaignNow == null || factionNow == null)
            {
                campaign.Target = null;
                faction.Target = null;
                current = null;
                Session = null;
                StartDate = null;
            }
            else if (!ReferenceEquals(campaign.Target, campaignNow) || !ReferenceEquals(faction.Target, factionNow))
            {
                // Another faction in the same load has no date: the load is too early for it, and the
                // server would set aside what it recorded since.
                StartDate = ReferenceEquals(campaign.Target, campaignNow) ? null : loadDate;
                loadDate = null;
                campaign.Target = campaignNow;
                faction.Target = factionNow;
                current = new object();
                Session = Guid.NewGuid().ToString();
            }
            return current;
        }
    }
}
