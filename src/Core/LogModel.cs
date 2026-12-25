using System.Collections.Generic;
using Newtonsoft.Json;

// The document of contract/log.schema.json. The rules in Model.cs apply here too.
namespace TerraInvictaAdvisor.Core
{
    public sealed class LogDoc
    {
        [JsonProperty("format_version")]
        public int FormatVersion { get; set; } = 1;

        [JsonProperty("mod_version", Required = Required.Always)]
        public string ModVersion { get; set; }

        [JsonProperty("session", Required = Required.Always)]
        public string Session { get; set; }

        [JsonProperty("campaign_id", NullValueHandling = NullValueHandling.Ignore)]
        public string CampaignId { get; set; }

        [JsonProperty("game_date", Required = Required.Always)]
        public string GameDate { get; set; }

        [JsonProperty("kept_from")]
        public string KeptFrom { get; set; }

        [JsonProperty("errors", Required = Required.Always)]
        public List<string> Errors { get; set; } = new List<string>();

        [JsonProperty("entries", Required = Required.Always)]
        public List<LogEntry> Entries { get; set; } = new List<LogEntry>();

        [JsonProperty("payments", NullValueHandling = NullValueHandling.Ignore)]
        public List<Payment> Payments { get; set; }
    }

    // A line that the game told the player.
    public sealed class LogEntry
    {
        [JsonProperty("number")]
        public int Number { get; set; }

        [JsonProperty("date", Required = Required.Always)]
        public string Date { get; set; }

        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        [JsonProperty("text", Required = Required.Always)]
        public string Text { get; set; }

        [JsonProperty("report")]
        public string Report { get; set; }

        [JsonProperty("outcome")]
        public string Outcome { get; set; }

        [JsonProperty("trade", NullValueHandling = NullValueHandling.Ignore)]
        public MadeTrade Trade { get; set; }

        public override string ToString()
        {
            return "log entry";
        }
    }

    public sealed class MadeTrade
    {
        [JsonProperty("deal", Required = Required.Always)]
        public Deal Deal { get; set; }

        [JsonProperty("completed")]
        public bool? Completed { get; set; }

        public override string ToString()
        {
            return "trade";
        }
    }

    // A row of the ledger of the player's faction.
    public sealed class Payment
    {
        [JsonProperty("date", Required = Required.Always)]
        public string Date { get; set; }

        [JsonProperty("reason", Required = Required.Always)]
        public string Reason { get; set; }

        [JsonProperty("resource", Required = Required.Always)]
        public string Resource { get; set; }

        [JsonProperty("amount")]
        public double Amount { get; set; }

        public override string ToString()
        {
            return "payment";
        }
    }
}
