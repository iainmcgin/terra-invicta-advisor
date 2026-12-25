using System.Collections.Generic;
using System.Globalization;
using Newtonsoft.Json;
using Newtonsoft.Json.Converters;
using Newtonsoft.Json.Serialization;

// The document of contract/odds.schema.json. The rules in Model.cs apply here too.
namespace TerraInvictaAdvisor.Core
{
    public sealed class OddsDoc
    {
        [JsonProperty("format_version")]
        public int FormatVersion { get; set; } = 1;

        [JsonProperty("session", Required = Required.Always)]
        public string Session { get; set; }

        [JsonProperty("game_date", Required = Required.Always)]
        public string GameDate { get; set; }

        [JsonProperty("complete")]
        public bool Complete { get; set; }

        [JsonProperty("evaluations")]
        public int Evaluations { get; set; }

        [JsonProperty("cap")]
        public int Cap { get; set; }

        [JsonProperty("entries", Required = Required.Always)]
        public List<Entry> Entries { get; set; } = new List<Entry>();

        [JsonProperty("not_computed", Required = Required.Always)]
        public List<NotComputed> NotComputed { get; set; } = new List<NotComputed>();

        [JsonProperty("skipped_missions", Required = Required.Always)]
        public List<SkippedMission> SkippedMissions { get; set; } = new List<SkippedMission>();

        [JsonProperty("errors", Required = Required.Always)]
        public List<string> Errors { get; set; } = new List<string>();
    }

    public sealed class Entry
    {
        [JsonProperty("councilor", Required = Required.Always)]
        public Ref Councilor { get; set; }

        [JsonProperty("mission", Required = Required.Always)]
        public string Mission { get; set; }

        [JsonProperty("mission_name", Required = Required.Always)]
        public string MissionName { get; set; }

        [JsonProperty("target", Required = Required.Always)]
        public Ref Target { get; set; }

        [JsonProperty("certain")]
        public bool Certain { get; set; }

        [JsonProperty("resource")]
        public string Resource { get; set; }

        [JsonProperty("chances", Required = Required.Always)]
        public List<Chance> Chances { get; set; } = new List<Chance>();

        public override string ToString()
        {
            return Label.Of("mission", Mission, MissionName)
                + (Councilor == null ? "" : " by councilor " + Councilor) + (Target == null ? "" : " on target " + Target);
        }
    }

    public sealed class Chance
    {
        [JsonProperty("spend")]
        public double Spend { get; set; }

        // C# does not allow a member to have its type's name.
        [JsonProperty("chance")]
        public double Value { get; set; }

        // Left out when false, which keeps the file short.
        [JsonProperty("worked_out", DefaultValueHandling = DefaultValueHandling.Ignore)]
        public bool WorkedOut { get; set; }

        // The player cannot pay this spend.
        [JsonProperty("above_stock", DefaultValueHandling = DefaultValueHandling.Ignore)]
        public bool AboveStock { get; set; }

        public override string ToString()
        {
            return "spend " + Spend.ToString(CultureInfo.InvariantCulture);
        }
    }

    public sealed class NotComputed
    {
        [JsonProperty("councilor", Required = Required.Always)]
        public Ref Councilor { get; set; }

        [JsonProperty("mission", Required = Required.Always)]
        public string Mission { get; set; }

        [JsonProperty("mission_name", Required = Required.Always)]
        public string MissionName { get; set; }

        [JsonConverter(typeof(StringEnumConverter), typeof(CamelCaseNamingStrategy))]
        [JsonProperty("spend_level")]
        public SpendLevel SpendLevel { get; set; }

        [JsonProperty("targets_missing")]
        public int TargetsMissing { get; set; }

        public override string ToString()
        {
            return Label.Of("mission", Mission, MissionName)
                + (Councilor == null ? "" : " by councilor " + Councilor) + ", spend level " + SpendLevel;
        }
    }

    // A mission that is never evaluated. It does not make the sweep incomplete.
    public sealed class SkippedMission
    {
        [JsonProperty("councilor", Required = Required.Always)]
        public Ref Councilor { get; set; }

        [JsonProperty("mission", Required = Required.Always)]
        public string Mission { get; set; }

        [JsonProperty("mission_name", Required = Required.Always)]
        public string MissionName { get; set; }

        public override string ToString()
        {
            return Label.Of("mission", Mission, MissionName) + (Councilor == null ? "" : " by councilor " + Councilor);
        }
    }
}
