using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace TerraInvictaAdvisor.Core
{
    // The game sends no message for a trade, so the mod makes the log's line itself.
    public static class Deals
    {
        // Null: the trade was cancelled, or nothing was on the table.
        public static MadeTrade Judge(TradeEnd end)
        {
            Deal last = end.Table ?? end.Seen;
            bool? made = WasMade(end, last);
            Deal deal = made == true ? WhatChangedHands(end, last) : last;
            return made == false || IsEmpty(deal) ? null : new MadeTrade { Deal = deal, Completed = made };
        }

        // The game carries out all parts of a deal at once or none, so one is enough. The surest sign first: an org or
        // hab can also move for another reason soon after the window has closed.
        private static bool? WasMade(TradeEnd end, Deal last)
        {
            if (end.Paid.Count > 0 || end.Got.Count > 0) return true;
            if (end.Unreadable) return null;
            if (end.TreatyMade == true) return true;
            if (WasRefunded(end)) return false;
            if (last.Give.Concat(last.Get).Any(i => i.Amount.HasValue)) return false; // It would be in the ledger.
            if (end.Given.Count > 0 || end.Received.Count > 0) return true;
            bool wouldShow = last.Give.Any(HasOwner) || last.Get.Count > 0 || end.TreatyMade == false;
            return wouldShow ? false : (bool?)null;
        }

        private static bool WasRefunded(TradeEnd end)
        {
            return end.Price.HasValue && end.GainsAfter.Count(g => g == end.Price) > end.GainsBefore.Count(g => g == end.Price);
        }

        // The table alone can be wrong, because the window still reacts while the trade is carried out. It lowers an amount
        // to what the player has left, and takes off the orgs that are no longer their owner's.
        private static Deal WhatChangedHands(TradeEnd end, Deal last)
        {
            return new Deal
            {
                Faction = last.Faction,
                Give = Side(end.Paid, last.Give, end.Given),
                Get = Side(end.Got, last.Get, end.Received),
                Treaty = last.Treaty,
                ExchangeIntel = last.ExchangeIntel,
                // It depends on whether one side is empty, which those changes can make so.
                ImprovesRelations = end.Seen.ImprovesRelations,
            };
        }

        private static List<DealItem> Side(Dictionary<string, double> booked, List<DealItem> last, List<DealItem> moved)
        {
            List<DealItem> items = booked.Select(b => new DealItem { Kind = "resource", Name = b.Key, Amount = b.Value }).ToList();
            items.AddRange(last.Where(i => !i.Amount.HasValue));
            items.AddRange(moved.Where(m => !last.Any(i => i.Kind == m.Kind && i.Id == m.Id && i.Name == m.Name)));
            return items;
        }

        private static bool HasOwner(DealItem item)
        {
            return item.Id.HasValue;
        }

        private static bool IsEmpty(Deal deal)
        {
            return deal.Give.Count == 0 && deal.Get.Count == 0 && deal.Treaty == null && !deal.ExchangeIntel;
        }

        public static string Text(Deal deal, bool? completed)
        {
            bool made = completed == true;
            var parts = new List<string>
            {
                made ? "Trade with " + deal.Faction.Name : "Trade offered to or by " + deal.Faction.Name + ", result not known",
            };
            if (deal.Give.Count > 0) parts.Add((made ? "You gave: " : "You give: ") + List(deal.Give));
            if (deal.Get.Count > 0) parts.Add((made ? "You got: " : "You get: ") + List(deal.Get));
            if (deal.Treaty != null) parts.Add("Treaty: " + TreatyName(deal.Treaty));
            if (deal.ExchangeIntel) parts.Add("Intel exchanged once");
            if (deal.ImprovesRelations) parts.Add("Better relations");
            return string.Join(". ", parts) + ".";
        }

        private static string List(List<DealItem> items)
        {
            return string.Join(", ", items.Select(i => i.Amount.HasValue
                ? i.Amount.Value.ToString("0.##", CultureInfo.InvariantCulture) + " " + i.Name : i.Name + " (" + i.Kind + ")"));
        }

        private static string TreatyName(string treaty)
        {
            return treaty == "NAP" ? "non-aggression pact" : treaty == "Intel" ? "intel sharing" : treaty.ToLowerInvariant();
        }
    }

    // What the game says after the trade window has closed.
    public sealed class TradeEnd
    {
        public Deal Seen; // At the last look before the window closed.
        public Deal Table; // What is still on the table. Null: another window has taken its place.

        // New rows of the ledger since the window opened, as positive amounts.
        public Dictionary<string, double> Paid = new Dictionary<string, double>();
        public Dictionary<string, double> Got = new Dictionary<string, double>();

        // Gains of Influence without a label, at the moment of the last look: those that it saw, and those of now. One more
        // of the price of the Contact mission is its refund. Null: another faction's offer, whose price is not the player's.
        public double? Price;
        public List<double> GainsBefore = new List<double>();
        public List<double> GainsAfter = new List<double>();

        // The orgs, habs and projects that were on the table and that the other side has now.
        public List<DealItem> Given = new List<DealItem>();
        public List<DealItem> Received = new List<DealItem>();
        public bool Unreadable; // Only `Seen` is known.
        public bool? TreatyMade; // Null: none on the table, or it was in force before.
    }

    // The newest rows of the ledger, which the game keeps in one list for each label.
    public sealed class PaymentList
    {
        public const int Limit = 300;

        public const string DailyIncome = "Daily Income";
        public const string TradeDebit = "Trade Debit";
        public const string TradeCredit = "Trade Credit";

        // The labels in the game's code. The label itself is not written: some are the name of a class, a number, or
        // name the faction that took something.
        internal static readonly Dictionary<string, string> Reasons = new Dictionary<string, string>
        {
            { TradeDebit, "trade" }, { TradeCredit, "trade" },
            { "Flat Mission Cost", "mission" },
            { "Narrative Event", "event_choice" },
            { "Hire Councilor", "councilor_hired" }, { "Augmentation", "councilor_augmented" },
            { "Purchase Org", "org_bought" }, { "Sell Org", "org_sold" }, { "Transfer Org", "org_moved" },
            { "Direct Invest", "direct_investment" }, { "Sell Space Resources To Earth", "space_resources_sold" },
            { "Resupply Cancel", "operation_cancelled" }, { "Repair Cancel", "operation_cancelled" },
            { "Ship Construction", "ship" }, { "Cancel Ship", "ship_cancelled" }, { "Shipyard Removal Refund", "ship_cancelled" },
            { "Construct Hab Module", "hab_module" }, { "Decommission", "hab_decommissioned" },
            { "Decomission Refund", "hab_decommissioned" }, // The game's spelling.
            { "Scuttle", "scuttled" }, { "Salvage", "salvage" }, { "Hab Destruction Salvage", "salvage" },
            { "Fighter Launch", "combat" }, { "Ramming", "combat" },
            { "Relationship Change", "relations" }, { "Offer Alliance", "relations" }, { "Declare War", "relations" },
            { "Project Completion", "project_done" }, { "Objective Completed", "objective_done" }, { "Global Milestone", "milestone" },
            { "Spoils", "spoils" },
            { "Turn Councilor", "mission_reward" }, { "Steal Project", "mission_reward" },
            { "Abductions", "mission_reward" }, { "Alien Facility Assault", "mission_reward" },
        };

        private readonly List<KeyValuePair<DateTime, Payment>> rows = new List<KeyValuePair<DateTime, Payment>>(); // Newest first.

        // `isMission`: the label is the data name of a mission.
        public static string ReasonOf(string label, bool isMission)
        {
            string reason;
            if (isMission) return "mission";
            if (label == null) return "other";
            if (Reasons.TryGetValue(label, out reason)) return reason;
            // The class of the operation.
            if (label.IndexOf("Operation", StringComparison.Ordinal) >= 0 || label.EndsWith("NuclearWeaponsStrike", StringComparison.Ordinal)) return "operation";
            return label.StartsWith("Effect.", StringComparison.Ordinal) ? "effect" : "other";
        }

        // False: this one and all that are older are too old. For each label, add the newest first.
        public bool Add(DateTime when, string reason, string resource, double amount)
        {
            if (rows.Count == Limit && when <= rows[Limit - 1].Key) return false;
            if (double.IsNaN(amount) || double.IsInfinity(amount)) return true;
            int at = rows.Count;
            while (at > 0 && rows[at - 1].Key < when) at--;
            rows.Insert(at, new KeyValuePair<DateTime, Payment>(when, new Payment
            {
                Date = when.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture),
                Reason = reason,
                Resource = resource,
                Amount = amount,
            }));
            if (rows.Count > Limit) rows.RemoveAt(Limit);
            return true;
        }

        public List<Payment> ToList()
        {
            return rows.Select(r => r.Value).ToList();
        }
    }
}
