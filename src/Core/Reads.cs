using System;
using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // Reads that are not part of a record: conditions and lists.
    public static class Reads
    {
        // A condition that throws counts as false and is not reported: a report would say that the
        // hidden thing exists.
        public static bool Holds(Func<bool> condition)
        {
            try
            {
                return condition();
            }
            catch (Exception)
            {
                return false;
            }
        }

        // For conditions on things that are never hidden. `description` is general, and is
        // reported once however many of them fail.
        public static bool HoldsOrReports(string description, Func<bool> condition, List<string> errors)
        {
            try
            {
                return condition();
            }
            catch (Exception e)
            {
                ReportOnce(description + " could not be read (" + e.GetType().Name + ")", errors);
                return false;
            }
        }

        // Whether `condition` is true for one of them. Null: true for none, and it failed for at least one.
        public static bool? AnyHolds<T>(IEnumerable<T> items, Func<T, bool> condition)
        {
            bool failed = false;
            foreach (T item in items)
            {
                try
                {
                    if (condition(item)) return true;
                }
                catch (Exception)
                {
                    failed = true;
                }
            }
            return failed ? (bool?)null : false;
        }

        // For failures that may not say how many things they concern.
        public static void ReportOnce(string error, List<string> errors)
        {
            if (!errors.Contains(error)) errors.Add(error);
        }

        // `description` must name the list in general words, because its items may be hidden.
        public static T[] List<T>(string description, Func<T[]> read, List<string> errors)
        {
            string reason = "";
            try
            {
                T[] items = read();
                if (items != null) return items;
            }
            catch (Exception e)
            {
                reason = " (" + e.GetType().Name + ")";
            }
            errors.Add(description + " could not be read" + reason);
            return new T[0];
        }

        // One step of an optional section. When it throws, `drop` runs and the section ends.
        // `name` must be general, like the description of a list. `log` gets it with the exception.
        public static bool Moves(IEnumerator<object> section, string name, Action drop, List<string> errors,
            Action<string, Exception> log)
        {
            try
            {
                return section.MoveNext();
            }
            catch (Exception e)
            {
                drop();
                errors.Add(name + " left out: " + e.GetType().Name);
                log(name + " left out", e);
                return false;
            }
        }

        // For things that may not be reported: null when the read fails.
        public static T OrNull<T>(Func<T> read) where T : class
        {
            try
            {
                return read();
            }
            catch (Exception)
            {
                return null;
            }
        }

        // OrNull for a number. Null also when it is not finite, because DocumentRepair would leave out a record
        // without a list of unknown fields for that.
        public static double? NumberOrNull(Func<double> read)
        {
            try
            {
                double value = read();
                return double.IsNaN(value) || double.IsInfinity(value) ? (double?)null : value;
            }
            catch (Exception)
            {
                return null;
            }
        }
    }

    // Reads the fields of one record that the player is known to see. A failed read becomes a null
    // that is listed as unknown, or drops the record where the contract does not allow that. It
    // never becomes a default: a 0 or an empty list would be taken for the real value.
    public sealed class RecordReads
    {
        private readonly object record; // Its ToString names it in `errors`.
        private readonly List<string> unknown; // Null for a record that has no such list.
        private readonly List<string> errors;

        // One for each type of record. The text of a game object could name something hidden, so no
        // other object is accepted.
        public RecordReads(Faction record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(Nation record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(Councilor record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(Hab record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(Fleet record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(SpaceBody record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(HabSite record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(Org record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        public RecordReads(Alien record, List<string> errors) : this(record, record.Unknown, errors)
        {
        }

        // These have no list of unknown fields. A null field there would mean "none".
        public RecordReads(Tech record, List<string> errors) : this(record, null, errors)
        {
        }

        public RecordReads(Project record, List<string> errors) : this(record, null, errors)
        {
        }

        public RecordReads(MissionReport record, List<string> errors) : this(record, null, errors)
        {
        }

        public RecordReads(ToldEvent record, List<string> errors) : this(record, null, errors)
        {
        }

        public RecordReads(AlienSite record, List<string> errors) : this(record, null, errors)
        {
        }

        public RecordReads(PlayerObjective record, List<string> errors) : this(record, null, errors)
        {
        }

        private RecordReads(object record, List<string> unknown, List<string> errors)
        {
            this.record = record;
            this.unknown = unknown;
            this.errors = errors;
        }

        // The record must be left out. The reason is already in `errors`.
        public bool Broken { get; private set; }

        public T Required<T>(string field, Func<T> read)
        {
            try
            {
                return read();
            }
            catch (Exception e)
            {
                Drop(field, e);
                return default(T);
            }
        }

        // A null from `read` means none.
        public T Optional<T>(string field, Func<T> read)
        {
            RefuseDefault<T>(field);
            try
            {
                return read();
            }
            catch (Exception e)
            {
                if (unknown == null)
                {
                    Drop(field, e);
                }
                else
                {
                    errors.Add(record + ": " + Failure(field, e));
                    Hide(field);
                }
                return default(T);
            }
        }

        // `visible` is evaluated first, and `read` only when that is true.
        public T Gated<T>(string field, Func<bool> visible, Func<T> read)
        {
            RefuseDefault<T>(field);
            if (Reads.Holds(visible)) return Optional(field, read);
            Hide(field);
            return default(T);
        }

        // For a value that the game may not have worked out yet. `ready` is evaluated only when `visible` is true.
        // `notReady` must be general: it is reported once, for all records together. Null: no report.
        public T GatedWhenReady<T>(string field, Func<bool> visible, Func<bool> ready, string notReady, Func<T> read)
        {
            return Gated(field, visible, () =>
            {
                if (Reads.Holds(ready)) return read();
                Hide(field);
                if (notReady != null) Reads.ReportOnce(notReady, errors);
                return default(T);
            });
        }

        public void Hide(string field)
        {
            if (!unknown.Contains(field)) unknown.Add(field);
        }

        // An int would turn "hidden" and "failed" into 0. Use int?.
        private static void RefuseDefault<T>(string field)
        {
            if (default(T) != null) throw new ArgumentException(field + " is read as a type that cannot be null");
        }

        private void Drop(string field, Exception e)
        {
            // One reason is enough.
            if (!Broken) errors.Add(record + " left out: " + Failure(field, e));
            Broken = true;
        }

        // Not the exception's message, which could quote a hidden value.
        private static string Failure(string field, Exception e)
        {
            return field + " could not be read (" + e.GetType().Name + ")";
        }
    }
}
