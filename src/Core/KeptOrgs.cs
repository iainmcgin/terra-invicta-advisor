using System;
using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // The orgs of one opened trade window. They do not change while it is open, and there can be a hundred:
    // reading them on every pass would take many frames each second.
    public sealed class KeptOrgs
    {
        // An org goes into several documents, which the writer's thread owns. There DocumentRepair can take out a value
        // that is not a finite number, so the main thread only passes the org on. `unknown` then names the field in
        // every document, and `errors` only in the first.
        private readonly Dictionary<int, Org> orgs = new Dictionary<int, Org>();
        private readonly HashSet<int> complete = new HashSet<int>();

        // `read` gets a list for its errors, and returns null for an org to leave out. After an error the
        // org is read again in the next pass, or `errors` would name it only once. False: nothing was read.
        public bool Read(int id, Func<List<string>, Org> read, List<string> errors)
        {
            if (complete.Contains(id)) return false;
            var failed = new List<string>();
            orgs[id] = read(failed);
            if (failed.Count == 0) complete.Add(id);
            errors.AddRange(failed);
            return true;
        }

        // Null: left out or never read.
        public Org Of(int id)
        {
            Org org;
            return orgs.TryGetValue(id, out org) ? org : null;
        }
    }
}
