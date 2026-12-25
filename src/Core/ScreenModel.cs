using System.Collections.Generic;
using Newtonsoft.Json;

// The document of contract/screen.schema.json. The rules in Model.cs apply here too.
namespace TerraInvictaAdvisor.Core
{
    public sealed class ScreenDoc
    {
        [JsonProperty("format_version")]
        public int FormatVersion { get; set; } = 1;

        [JsonProperty("session", Required = Required.Always)]
        public string Session { get; set; }

        [JsonProperty("game_date", Required = Required.Always)]
        public string GameDate { get; set; }

        [JsonProperty("paused")]
        public bool? Paused { get; set; }

        [JsonProperty("speed")]
        public string Speed { get; set; }

        [JsonProperty("waiting_for_answer")]
        public bool? WaitingForAnswer { get; set; }

        [JsonProperty("screen")]
        public string Screen { get; set; }

        [JsonProperty("tab")]
        public string Tab { get; set; }

        [JsonProperty("own_panel")]
        public Shown OwnPanel { get; set; }

        [JsonProperty("detail_panel")]
        public Shown DetailPanel { get; set; }

        [JsonProperty("chosen", Required = Required.Always)]
        public List<Shown> Chosen { get; set; } = new List<Shown>();

        [JsonProperty("dialogs", Required = Required.Always)]
        public List<Dialog> Dialogs { get; set; } = new List<Dialog>();

        [JsonProperty("choice", NullValueHandling = NullValueHandling.Ignore)]
        public Choice Choice { get; set; }

        [JsonProperty("trade", NullValueHandling = NullValueHandling.Ignore)]
        public Trade Trade { get; set; }

        [JsonProperty("mission_phase")]
        public string MissionPhase { get; set; }

        [JsonProperty("mission_being_assigned")]
        public AssignedMission MissionBeingAssigned { get; set; }

        [JsonProperty("assigned_missions", Required = Required.Always)]
        public List<AssignedMission> AssignedMissions { get; set; } = new List<AssignedMission>();

        [JsonProperty("without_mission", Required = Required.Always)]
        public List<Ref> WithoutMission { get; set; } = new List<Ref>();

        [JsonProperty("errors", Required = Required.Always)]
        public List<string> Errors { get; set; } = new List<string>();
    }

    // Something that the player has open or has selected.
    public sealed class Shown
    {
        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        [JsonProperty("id")]
        public int? Id { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("data_name")]
        public string DataName { get; set; }

        [JsonProperty("nation")]
        public Ref Nation { get; set; }

        public override string ToString()
        {
            return "something on the screen";
        }
    }

    public sealed class Dialog
    {
        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        [JsonProperty("title")]
        public string Title { get; set; }

        public override string ToString()
        {
            return "dialog";
        }
    }

    // An event that waits for the player to choose.
    public sealed class Choice
    {
        [JsonProperty("text", Required = Required.Always)]
        public string Text { get; set; }

        [JsonProperty("options", Required = Required.Always)]
        public List<ChoiceOption> Options { get; set; } = new List<ChoiceOption>();

        public override string ToString()
        {
            return "choice";
        }
    }

    public sealed class ChoiceOption
    {
        [JsonProperty("label", Required = Required.Always)]
        public string Label { get; set; }

        [JsonProperty("detail")]
        public string Detail { get; set; }

        [JsonProperty("available")]
        public bool? Available { get; set; }

        public override string ToString()
        {
            return "option";
        }
    }

    // The trade window, which a Contact mission opens.
    public sealed class Trade
    {
        [JsonProperty("deal", Required = Required.Always)]
        public Deal Deal { get; set; }

        [JsonProperty("answer")]
        public string Answer { get; set; }

        [JsonProperty("can_accept")]
        public bool CanAccept { get; set; }

        [JsonProperty("attitude")]
        public string Attitude { get; set; }

        [JsonProperty("offers", NullValueHandling = NullValueHandling.Ignore)]
        public TradeOffers Offers { get; set; }

        [JsonProperty("their_offer", NullValueHandling = NullValueHandling.Ignore)]
        public bool? TheirOffer { get; set; }

        public override string ToString()
        {
            return "trade";
        }
    }

    // What can be put on the table.
    public sealed class TradeOffers
    {
        [JsonProperty("mine", Required = Required.Always)]
        public TradeSide Mine { get; set; }

        [JsonProperty("theirs", Required = Required.Always)]
        public TradeSide Theirs { get; set; }

        [JsonProperty("treaties", Required = Required.Always)]
        public List<OfferedItem> Treaties { get; set; } = new List<OfferedItem>();

        public override string ToString()
        {
            return "offers of a trade";
        }
    }

    public sealed class TradeSide
    {
        [JsonProperty("resources")]
        public Dictionary<string, double> Resources { get; set; }

        [JsonProperty("limits")]
        public Dictionary<string, double> Limits { get; set; }

        [JsonProperty("orgs", Required = Required.Always)]
        public List<OfferedOrg> Orgs { get; set; } = new List<OfferedOrg>();

        [JsonProperty("habs", Required = Required.Always)]
        public List<OfferedItem> Habs { get; set; } = new List<OfferedItem>();

        [JsonProperty("projects", Required = Required.Always)]
        public List<OfferedItem> Projects { get; set; } = new List<OfferedItem>();

        [JsonProperty("unknown", Required = Required.Always)]
        public List<string> Unknown { get; set; } = new List<string>();

        public override string ToString()
        {
            return "side of a trade";
        }
    }

    public sealed class OfferedOrg
    {
        [JsonProperty("can_add")]
        public bool CanAdd { get; set; }

        [JsonProperty("org", Required = Required.Always)]
        public Org Org { get; set; }

        public override string ToString()
        {
            return Org == null ? "org in a trade" : Org.ToString();
        }
    }

    public sealed class OfferedItem
    {
        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("id")]
        public int? Id { get; set; }

        [JsonProperty("data_name")]
        public string DataName { get; set; }

        [JsonProperty("can_add")]
        public bool CanAdd { get; set; }

        public override string ToString()
        {
            return string.IsNullOrEmpty(Name) ? "item in a trade" : Name;
        }
    }

    // What lies on the table. Also in log.dat.
    public sealed class Deal
    {
        [JsonProperty("faction", Required = Required.Always)]
        public Ref Faction { get; set; }

        [JsonProperty("give", Required = Required.Always)]
        public List<DealItem> Give { get; set; } = new List<DealItem>();

        [JsonProperty("get", Required = Required.Always)]
        public List<DealItem> Get { get; set; } = new List<DealItem>();

        [JsonProperty("treaty")]
        public string Treaty { get; set; }

        [JsonProperty("exchange_intel")]
        public bool ExchangeIntel { get; set; }

        [JsonProperty("improves_relations")]
        public bool ImprovesRelations { get; set; }

        // With lists of its own. The items are the same: DocumentRepair takes a broken one out, but does not change it.
        public Deal Copy()
        {
            return new Deal
            {
                Faction = Faction,
                Give = new List<DealItem>(Give),
                Get = new List<DealItem>(Get),
                Treaty = Treaty,
                ExchangeIntel = ExchangeIntel,
                ImprovesRelations = ImprovesRelations,
            };
        }

        public override string ToString()
        {
            return "deal";
        }
    }

    public sealed class DealItem
    {
        [JsonProperty("kind", Required = Required.Always)]
        public string Kind { get; set; }

        [JsonProperty("name", Required = Required.Always)]
        public string Name { get; set; }

        [JsonProperty("amount")]
        public double? Amount { get; set; }

        [JsonProperty("id")]
        public int? Id { get; set; }

        public override string ToString()
        {
            return "part of a deal";
        }
    }

    public sealed class AssignedMission
    {
        [JsonProperty("councilor", Required = Required.Always)]
        public Ref Councilor { get; set; }

        [JsonProperty("mission", Required = Required.Always)]
        public string Mission { get; set; }

        [JsonProperty("mission_name", Required = Required.Always)]
        public string MissionName { get; set; }

        [JsonProperty("target")]
        public Shown Target { get; set; }

        [JsonProperty("resource")]
        public string Resource { get; set; }

        [JsonProperty("spend")]
        public double? Spend { get; set; }

        public override string ToString()
        {
            return "assigned mission";
        }
    }
}
