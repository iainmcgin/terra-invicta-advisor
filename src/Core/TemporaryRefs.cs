using System;
using System.Collections.Generic;
using System.Linq;

namespace TerraInvictaAdvisor.Core
{
    // Refs for the councilors in one odds sweep. One that the player cannot identify gets a temporary
    // number: with the real ID, an older file would give the name after intel has decayed, and the
    // game makes the IDs of a faction's councilors one after another.
    //
    // The first answer about a councilor stands for the whole sweep, because rows are grouped by ID.
    public sealed class TemporaryRefs<T> where T : class
    {
        // Far from the numbers in the snapshot, so that nobody takes one number in both files for one councilor.
        private int next = -1001;

        private readonly Func<T, Ref> identify;
        private readonly Func<T, string> placeOf;
        private readonly List<KeyValuePair<T, Ref>> decided = new List<KeyValuePair<T, Ref>>();

        // `identify` returns null for one that the player cannot identify. If it fails, that counts too.
        // `placeOf` returns the place that the player sees for such a one, or null. In the game's list of
        // targets it is all that tells two of them apart.
        public TemporaryRefs(Func<T, Ref> identify, Func<T, string> placeOf)
        {
            this.identify = identify;
            this.placeOf = placeOf;
        }

        public Ref For(T item)
        {
            foreach (KeyValuePair<T, Ref> earlier in decided)
            {
                if (ReferenceEquals(earlier.Key, item)) return earlier.Value;
            }
            Ref known = Reads.OrNull(() => identify(item));
            if (known == null || known.Name == null) known = new Ref { Id = next--, Name = UnidentifiedCouncilors.NameAt(Reads.OrNull(() => placeOf(item))) };
            decided.Add(new KeyValuePair<T, Ref>(item, known));
            return known;
        }

        // The game lists targets faction by faction, so an unidentified one between two of a faction
        // would belong to it. New ones are numbered in a random order. It comes from Guid, because the
        // game's own random numbers may not be used.
        public T[] UnidentifiedLast(T[] items, Func<T, bool> isCouncilor)
        {
            foreach (T item in items.Where(isCouncilor).OrderBy(i => Guid.NewGuid())) For(item);
            return items.OrderByDescending(i => isCouncilor(i) ? Math.Min(For(i).Id, 0) : 0).ToArray();
        }
    }
}
