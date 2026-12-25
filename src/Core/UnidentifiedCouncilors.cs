using System;
using System.Collections.Generic;
using System.Linq;

namespace TerraInvictaAdvisor.Core
{
    // The councilors of one snapshot that the player cannot identify. They are kept apart until all are
    // known, because the game's list goes faction by faction: a place in it would give the faction away.
    // TemporaryRefs says why they do not get their real IDs.
    public sealed class UnidentifiedCouncilors
    {
        public const string Name = "Unknown";

        // With the place where the player sees one, or null.
        public static string NameAt(string place)
        {
            return string.IsNullOrEmpty(place) ? Name : Name + " (" + place + ")";
        }

        private readonly List<KeyValuePair<Councilor, List<string>>> found = new List<KeyValuePair<Councilor, List<string>>>();

        // `errors` holds what went wrong with this record. In the document's own list, their place
        // between the errors of other councilors would show the same thing.
        public void Add(Councilor record, List<string> errors)
        {
            found.Add(new KeyValuePair<Councilor, List<string>>(record, errors));
        }

        // By location, which the player sees, and at random within one.
        public void WriteTo(SnapshotDoc doc)
        {
            int next = -1;
            foreach (KeyValuePair<Councilor, List<string>> one in found
                .OrderBy(f => f.Key.Location == null)
                .ThenBy(f => f.Key.Location, StringComparer.Ordinal)
                .ThenBy(f => Guid.NewGuid()))
            {
                one.Key.Id = next--;
                doc.Councilors.Add(one.Key);
                foreach (string error in one.Value) Reads.ReportOnce(error, doc.Errors);
            }
        }
    }
}
