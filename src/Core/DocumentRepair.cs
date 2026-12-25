using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using Newtonsoft.Json;

namespace TerraInvictaAdvisor.Core
{
    // Makes one document fit the contract by removing the least it can: NaN and infinity, which
    // JSON cannot hold, and nulls where the contract allows none. It goes by the declared property
    // types and Required.Always, so a field added to the model later is covered as well.
    internal sealed class DocumentRepair
    {
        private sealed class Member
        {
            public PropertyInfo Property;
            public string Name; // In the JSON.
            public bool Required;

            public Type Type
            {
                get { return Property.PropertyType; }
            }

            public object Of(object record)
            {
                return Property.GetValue(record, null);
            }
        }

        private readonly List<string> errors;
        private readonly List<object> path = new List<object>();
        private readonly Dictionary<Type, List<Member>> members = new Dictionary<Type, List<Member>>();

        public DocumentRepair(List<string> errors)
        {
            this.errors = errors;
        }

        // Throws, having changed nothing, when a part that cannot be left out is broken.
        public void Repair(object document)
        {
            List<string> problems = ProblemsOf(document, true);
            if (problems.Count > 0)
            {
                throw new InvalidOperationException("The document cannot be written: " + string.Join(", ", problems));
            }
            RepairParts(document);
        }

        // What makes the record unusable: bad required members, and those of its required objects.
        // Without an `unknown` list, bad nullable members too: their null would claim "none".
        //
        // A bad nullable record of the document itself is no such problem: RepairParts leaves it out, and `errors`, which
        // is beside it, says so. One name that is null would otherwise stop the whole file.
        private List<string> ProblemsOf(object record, bool isDocument = false)
        {
            bool canSayUnknown = UnknownOf(record.GetType()) != null;
            var problems = new List<string>();
            foreach (Member member in MembersOf(record.GetType()))
            {
                object value = member.Of(record);
                if (value == null)
                {
                    if (member.Required) problems.Add(member.Name + " missing");
                }
                else if (member.Type == typeof(double) || (member.Type == typeof(double?) && !canSayUnknown))
                {
                    if (!IsFinite((double)value)) problems.Add(member.Name + " not a finite number");
                }
                else if (value is Dictionary<string, double> && !canSayUnknown)
                {
                    foreach (string key in NonFiniteKeys((Dictionary<string, double>)value))
                    {
                        problems.Add(member.Name + "." + key + " not a finite number");
                    }
                }
                else if (IsRecord(member.Type) && (member.Required || !(canSayUnknown || isDocument)))
                {
                    foreach (string problem in ProblemsOf(value)) problems.Add(member.Name + "." + problem);
                }
            }
            return problems;
        }

        // For a record that has no problems of its own.
        private void RepairParts(object record)
        {
            path.Add(record);
            foreach (Member member in MembersOf(record.GetType()))
            {
                object value = member.Of(record);
                if (value == null || member.Type == typeof(double) || member.Type == typeof(string)) continue;

                if (member.Type == typeof(double?))
                {
                    if (!IsFinite((double)value)) MakeUnknown(record, member, " was not a finite number");
                }
                else if (value is Dictionary<string, double>)
                {
                    RepairMap(record, member.Name, (Dictionary<string, double>)value);
                }
                else if (value is IList)
                {
                    RepairList(member.Name, (IList)value);
                }
                else
                {
                    List<string> problems = ProblemsOf(value);
                    if (problems.Count == 0) RepairParts(value);
                    else MakeUnknown(record, member, " left out: " + string.Join(", ", problems));
                }
            }
            path.RemoveAt(path.Count - 1);
        }

        private void RepairMap(object record, string name, Dictionary<string, double> map)
        {
            foreach (string key in NonFiniteKeys(map))
            {
                map.Remove(key);
                ListAsUnknown(record, name + "." + key, " was not a finite number");
            }
        }

        private void RepairList(string name, IList list)
        {
            bool hadNull = false;
            int i = 0;
            while (i < list.Count)
            {
                object item = list[i];
                if (item == null)
                {
                    hadNull = true;
                    list.RemoveAt(i);
                    continue;
                }
                if (!(item is string))
                {
                    List<string> problems = ProblemsOf(item);
                    if (problems.Count > 0)
                    {
                        errors.Add(Where(item) + " left out: " + string.Join(", ", problems));
                        list.RemoveAt(i);
                        continue;
                    }
                    RepairParts(item);
                }
                i++;
            }
            if (hadNull) errors.Add(Where(null) + ": " + name + " had an empty item");
        }

        private void MakeUnknown(object record, Member member, string reason)
        {
            member.Property.SetValue(record, null, null);
            ListAsUnknown(record, member.Name, reason);
        }

        // Unlisted, a null or a missing key would mean "none", which is false. The document has no such list.
        private void ListAsUnknown(object record, string field, string reason)
        {
            errors.Add(Where(null) + ": " + field + reason);
            PropertyInfo list = UnknownOf(record.GetType());
            if (list != null)
            {
                var unknown = (List<string>)list.GetValue(record, null);
                if (!unknown.Contains(field)) unknown.Add(field);
            }
        }

        // Names the record at the end of `path`, or `item` inside it. The document is named only
        // when it is the record itself: every error is about it.
        private string Where(object item)
        {
            List<object> records = path.GetRange(1, path.Count - 1);
            if (item != null) records.Add(item);
            return records.Count == 0 ? "document" : string.Join(", ", records);
        }

        // Those that can need repair, or hold something that does.
        private List<Member> MembersOf(Type type)
        {
            List<Member> found;
            if (members.TryGetValue(type, out found)) return found;
            found = new List<Member>();
            foreach (PropertyInfo property in type.GetProperties())
            {
                Type declared = property.PropertyType;
                if (!declared.IsClass && declared != typeof(double) && declared != typeof(double?)) continue;
                object[] attributes = property.GetCustomAttributes(typeof(JsonPropertyAttribute), false);
                var json = attributes.Length == 0 ? null : (JsonPropertyAttribute)attributes[0];
                found.Add(new Member
                {
                    Property = property,
                    Name = json == null ? property.Name : json.PropertyName,
                    Required = json != null && json.Required == Required.Always,
                });
            }
            members.Add(type, found);
            return found;
        }

        private static PropertyInfo UnknownOf(Type type)
        {
            return type.GetProperty("Unknown");
        }

        private static List<string> NonFiniteKeys(Dictionary<string, double> map)
        {
            var keys = new List<string>();
            foreach (KeyValuePair<string, double> item in map)
            {
                if (!IsFinite(item.Value)) keys.Add(item.Key);
            }
            return keys;
        }

        private static bool IsRecord(Type type)
        {
            return type.IsClass && type != typeof(string) && !typeof(IEnumerable).IsAssignableFrom(type);
        }

        private static bool IsFinite(double value)
        {
            return !double.IsNaN(value) && !double.IsInfinity(value);
        }
    }
}
