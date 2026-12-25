using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;
using UnityEngine;

namespace TerraInvictaAdvisor
{
    // The trade window of one session. The game sends no message for a trade, so this looks at the table while the
    // window is open, and when it has closed, at whether what was on the table has changed hands.
    //
    // It only reads what the window's own rows hold. It never asks DiplomacyController or TradeAI for anything:
    // EvaluateTrade writes the offers and draws a random number, and TradeAI's values are hidden.
    internal sealed class TradeWatch
    {
        // Also read by the log pass, which can be dropped and then comes again.
        private readonly List<Finished> finished = new List<Finished>();
        private int lastNumber;
        private Open open; // Null: no window.

        public TradeWatch(string session)
        {
            Session = session;
        }

        public string Session { get; private set; }

        // A window has closed, with or without a trade, since this was last set to false.
        public bool HasClosed { get; set; }

        // Trades that are not in the log yet.
        public Finished[] ToLog
        {
            get { return finished.ToArray(); }
        }

        public void Logged(int count)
        {
            finished.RemoveRange(0, count);
        }

        internal sealed class Finished
        {
            public int Number;
            public DateTime When;
            public MadeTrade Trade;
        }

        private sealed class Open
        {
            // As it was when the window was first seen, before the player can have traded in it.
            public int FactionId;
            public int Mission;
            public DateTime Since;
            public int Debits;
            public int Credits;
            public string[] Treaties;
            public readonly KeptOrgs Orgs = new KeptOrgs(); // The orgs of both sides.

            // As the last pass saw it.
            public Deal Seen;
            public List<Thing> Things;
            public DateTime LastSeen;
            public float Price; // PrivateState.TradeMissionPrice. 0: the player paid none, as for another faction's offer.
            public List<double> Gains;
        }

        // An org, hab or project in the window. Its row can be gone when it is asked for. An org or hab leads to its
        // faction, so only its ID is kept: WorkerGate waits until the factions of an earlier save are gone.
        private sealed class Thing
        {
            public DealItem Item;
            public bool Given; // By the player.
            public TIProjectTemplate Project;

            public bool HasMoved(TIFactionState player, TIFactionState other)
            {
                if (Project != null) return !Given && player.availableProjects.Contains(Project); // Theirs are not known.
                TIGameState now = GameStateManager.FindGameState<TIGameState>(new GameStateID((int)Item.Id), true);
                if (now == null) return false;
                return (Item.Kind == "org" ? now.ref_faction : ((TIHabState)now).coreFaction) == (Given ? other : player);
            }
        }

        // Call on each screen pass. Returns the trade to show, or null.
        public Trade Look(TIFactionState player)
        {
            NotificationScreenController messages = NotificationScreenController.singleton;
            DiplomacyController window = WindowOf(messages);
            // Not whether it is drawn: a minimized window is still open.
            TIFactionState other = OtherIn(messages, window);
            // The mission too: two councilors can contact the same faction one after the other.
            int mission = other == null ? 0 : PrivateState.TradeMission(messages);
            if (open != null && (other == null || (int)other.ID != open.FactionId || mission != open.Mission))
            {
                Close(player, window, other == null);
            }
            if (other == null) return null;

            Deal deal = DealOn(window, other);
            DateTime now = TITimeState.Now().ExportTime();
            if (open == null)
            {
                open = new Open
                {
                    FactionId = (int)other.ID,
                    Mission = mission,
                    Since = now,
                    Debits = RowsSince(player, PaymentList.TradeDebit, now),
                    Credits = RowsSince(player, PaymentList.TradeCredit, now),
                    Treaties = InForce(player, other).ToArray(),
                };
            }
            open.Seen = deal;
            open.Things = ThingsIn(window, false).ToList();
            open.LastSeen = now;
            open.Price = PrivateState.TradeMissionPrice(messages);
            open.Gains = GainsAt(player, now);

            if (!IsDrawn(messages, window)) return null;
            return new Trade
            {
                Deal = deal.Copy(), // The writer's thread gets it, and `open` keeps the other.
                Answer = Collectors.TextOf(window.aiFeedbackDialogText.text),
                CanAccept = window.executeTradeButton.interactable,
                TheirOffer = Reads.AnyHolds(new[] { window }, PrivateState.IsTheirOffer), // Null: it failed.
                Attitude = Collectors.TextOf(window.aiFactionAttitudeText.text),
            };
        }

        private static DiplomacyController WindowOf(NotificationScreenController messages)
        {
            return messages == null ? null : messages.diplomacyController;
        }

        private static TIFactionState OtherIn(NotificationScreenController messages, DiplomacyController window)
        {
            return window != null && messages.factionDiplomacyTradeUIObject.activeSelf ? window.tradingFaction : null;
        }

        private static bool IsDrawn(NotificationScreenController messages, DiplomacyController window)
        {
            return messages.factionDiplomacyTradeUIObject.activeInHierarchy && window.tradeBodyObject.activeInHierarchy;
        }

        // What can be put on the table, after Look has returned a trade. One org in each step. If the window
        // is not the same any more, the document stays without it: the next pass is a second later.
        public IEnumerator<object> Offers(TIFactionState player, ScreenDoc doc)
        {
            Open watched = open;
            NotificationScreenController messages = NotificationScreenController.singleton;
            DiplomacyController window = WindowOf(messages);
            foreach (GameObject side in new[] { window.playerBankItemsContent, window.aiBankItemsContent })
            {
                bool mine = side == window.playerBankItemsContent;
                foreach (TIOrgState org in OffersOf(side).Where(o => o.Row.itemType == TradeItemType.Org).Select(o => o.Link.orgReference).ToArray())
                {
                    if (!watched.Orgs.Read((int)org.ID, errors => OrgIn(player, org, mine, errors), doc.Errors)) continue;
                    yield return null;
                    if (!IsSame(watched, messages, window)) yield break;
                }
            }
            doc.Trade.Offers = new TradeOffers
            {
                Mine = SideOf(window.playerBankItemsContent, watched.Orgs),
                Theirs = SideOf(window.aiBankItemsContent, watched.Orgs),
                Treaties = TreatiesIn(window).ToList(),
            };
        }

        private bool IsSame(Open watched, NotificationScreenController messages, DiplomacyController window)
        {
            TIFactionState other = OtherIn(messages, window);
            return open == watched && other != null && (int)other.ID == watched.FactionId
                && PrivateState.TradeMission(messages) == watched.Mission && IsDrawn(messages, window);
        }

        // The tooltip of the row has all of the record. The row has a picture of the councilor who has the org,
        // but their name is not for a player who cannot see their orgs.
        private static Org OrgIn(TIFactionState player, TIOrgState org, bool mine, List<string> errors)
        {
            TICouncilorState holder = org.assignedCouncilor;
            if (holder != null)
            {
                return Collectors.HeldOrg(org, holder, Reads.Holds(() => Collectors.NamesOrgsOf(player, holder)), errors);
            }
            return mine ? Collectors.OwnOrg(player, org, "pool", errors) : Collectors.TheirPoolOrg(org, errors);
        }

        // A row of the lists beside the table, and the row on the table that a click on it switches on.
        private struct Offer
        {
            public DiplomacyBankListItem Row;
            public DiplomacyTableListItem Link;
        }

        // Also the rows of a part that the player has folded: one click shows them. Not the rows that nothing
        // can be done with, as for a treaty that is in force.
        private static IEnumerable<Offer> OffersOf(GameObject side)
        {
            Transform rows = side.transform;
            for (int i = 0; i < rows.childCount; i++)
            {
                var row = rows.GetChild(i).GetComponent<DiplomacyBankListItem>();
                // The rows of the last window are there until the end of the frame. CleanupOldTradeItems marks
                // them, and a new row starts as valid (the prefab in the bundle `ui`).
                if (row == null || !row.isValid || row.dealTableLink == null) continue;
                var link = row.dealTableLink.GetComponent<DiplomacyTableListItem>();
                if (link != null) yield return new Offer { Row = row, Link = link };
            }
        }

        private static TradeSide SideOf(GameObject bank, KeptOrgs orgs)
        {
            var side = new TradeSide { Resources = new Dictionary<string, double>(), Limits = new Dictionary<string, double>() };
            foreach (Offer offer in OffersOf(bank))
            {
                bool canAdd = offer.Row.button.interactable;
                switch (offer.Row.itemType)
                {
                    case TradeItemType.Resource:
                        AddResource(side, offer);
                        break;
                    case TradeItemType.Org:
                        Org org = orgs.Of((int)offer.Link.orgReference.ID);
                        if (org != null) side.Orgs.Add(new OfferedOrg { CanAdd = canAdd, Org = org });
                        else if (!side.Unknown.Contains("orgs")) side.Unknown.Add("orgs"); // The list is not complete.
                        break;
                    case TradeItemType.Hab:
                        TIHabState hab = offer.Link.habReference;
                        side.Habs.Add(new OfferedItem { Name = JsonText.Clean(hab.displayName), Id = (int)hab.ID, CanAdd = canAdd });
                        break;
                    case TradeItemType.Project:
                        TIProjectTemplate project = offer.Link.projectReference;
                        side.Projects.Add(new OfferedItem { Name = JsonText.Clean(project.displayName), DataName = project.dataName, CanAdd = canAdd });
                        break;
                    case TradeItemType.Treaty: // TreatiesIn.
                    case TradeItemType.ExchangeIntel:
                    case TradeItemType.HateReduction: // What a deal does, not a thing to add.
                    case TradeItemType.Toggle: // Folds a part of the list.
                        break;
                    default:
                        Main.LogNote("A trade window offers a kind of thing that the mod does not know: " + (int)offer.Row.itemType);
                        break;
                }
            }
            // The row of a resource that the player does not have yet is off too, so only all of them say that the
            // part is folded.
            if (side.Resources != null && side.Resources.Count == 0) side.Resources = null;
            if (side.Resources == null) side.Unknown.Add("resources");
            if (side.Limits == null) side.Unknown.Add("limits");
            return side;
        }

        // From the texts, not from the faction: they are what the player sees.
        private static void AddResource(TradeSide side, Offer offer)
        {
            string name = offer.Link.factionResource.ToString();
            if (side.Resources != null && offer.Row.gameObject.activeSelf)
            {
                double? shown = Reads.NumberOrNull(() => ScreenValues.WholeAmount(offer.Row.quantityText.text));
                if (shown == null) side.Resources = null;
                else side.Resources[name] = shown.Value;
            }
            if (side.Limits != null && offer.Link.gameObject.activeSelf)
            {
                // The row on the table shows what is left of the limit, rounded. The input field calls
                // DiplomacyTableListItem.OnValueChanged after each key (its m_OnValueChanged in the bundle `ui`), but
                // that leaves the old number while the field is empty or has no number.
                double? left = Reads.NumberOrNull(() => ScreenValues.WholeAmount(offer.Link.quantityOwnedText.text));
                // In the player's culture, as DiplomacyController.EvaluateTrade reads it.
                double? sent = Reads.NumberOrNull(() => float.Parse(offer.Link.quantitySendInput.text, NumberFormatInfo.CurrentInfo));
                if (left == null || sent == null) side.Limits = null;
                else side.Limits[name] = Math.Round(left.Value + sent.Value, MidpointRounding.AwayFromZero);
            }
        }

        // Both sides list the same treaties, so only the other faction's list is read.
        private static IEnumerable<OfferedItem> TreatiesIn(DiplomacyController window)
        {
            DiplomacyBankListItem treaty = window.aiBankTreatyItem;
            TradeOffer.TreatyType which = window.aiTableTreatyItem.treaty;
            if (treaty.gameObject.activeSelf && which != TradeOffer.TreatyType.None)
            {
                yield return new OfferedItem { Name = which.ToString(), CanAdd = treaty.button.interactable };
            }
            DiplomacyBankListItem intel = window.aiBankExchangeIntelItem;
            if (intel.gameObject.activeSelf) yield return new OfferedItem { Name = "ExchangeIntel", CanAdd = intel.button.interactable };
        }

        // The table keeps its rows until a window opens again, so the last change before the click is in them.
        private void Close(TIFactionState player, DiplomacyController window, bool tableIsLast)
        {
            Open closed = open;
            HasClosed = true;
            open = null; // Before anything can fail, so that no trade is judged twice.
            MadeTrade trade;
            try
            {
                trade = Deals.Judge(EndOf(player, window, closed, tableIsLast));
            }
            catch (Exception e)
            {
                Main.LogFailure("the end of a trade could not be read", e);
                trade = Deals.Judge(new TradeEnd { Seen = closed.Seen, Unreadable = true });
            }
            if (trade != null) finished.Add(new Finished { Number = ++lastNumber, When = closed.Since, Trade = trade });
        }

        private static TradeEnd EndOf(TIFactionState player, DiplomacyController window, Open closed, bool tableIsLast)
        {
            TIFactionState other = GameStateManager.AllFactions().First(f => (int)f.ID == closed.FactionId);
            bool hasTable = tableIsLast && window != null && window.tradingFaction == other;
            Deal table = hasTable ? DealOn(window, other) : null;
            IEnumerable<Thing> candidates = hasTable ? WithTable(closed.Things, window) : closed.Things;
            List<Thing> moved = WithoutRepeats(candidates).Where(t => t.HasMoved(player, other)).ToList();
            return new TradeEnd
            {
                Seen = closed.Seen,
                Table = table,
                Paid = Booked(player, PaymentList.TradeDebit, closed.Since, closed.Debits),
                Got = Booked(player, PaymentList.TradeCredit, closed.Since, closed.Credits),
                Price = closed.Price > 0 ? closed.Price : (double?)null,
                GainsBefore = closed.Gains,
                GainsAfter = GainsAt(player, closed.LastSeen),
                Given = moved.Where(t => t.Given).Select(t => t.Item).ToList(),
                Received = moved.Where(t => !t.Given).Select(t => t.Item).ToList(),
                TreatyMade = IsTreatyMade(player, other, (table ?? closed.Seen).Treaty, closed.Treaties),
            };
        }

        // What the last pass saw and what the table has now. A project counts only if it is on the table now. An org
        // or hab counts also if its row is switched off, because the trade itself switches off the orgs that it moves.
        private static IEnumerable<Thing> WithTable(List<Thing> seen, DiplomacyController window)
        {
            return seen.Where(t => t.Project == null).Concat(ThingsIn(window, true));
        }

        private static IEnumerable<Thing> WithoutRepeats(IEnumerable<Thing> things)
        {
            return things.GroupBy(t => t.Item.Kind + t.Item.Id + t.Item.Name + t.Given).Select(g => g.First());
        }

        // Null: no treaty on the table, or it was in force before.
        private static bool? IsTreatyMade(TIFactionState player, TIFactionState other, string treaty, string[] before)
        {
            if (treaty == null || before.Contains(treaty)) return null;
            return InForce(player, other).Contains(treaty);
        }

        private static IEnumerable<Thing> ThingsIn(DiplomacyController window, bool alsoOff)
        {
            return ThingsOn(window.playerTableItemsContent, true, alsoOff).Concat(ThingsOn(window.aiTableItemsContent, false, alsoOff));
        }

        // `alsoOff`: also the orgs and habs that are not on the table.
        private static IEnumerable<Thing> ThingsOn(GameObject side, bool given, bool alsoOff)
        {
            foreach (DiplomacyTableListItem row in RowsOf(side, alsoOff))
            {
                bool isOrg = row.itemType == TradeItemType.Org;
                bool isHab = row.itemType == TradeItemType.Hab;
                bool isProject = row.itemType == TradeItemType.Project && row.gameObject.activeSelf;
                if (!isOrg && !isHab && !isProject) continue;
                yield return new Thing
                {
                    Item = ItemOf(row),
                    Given = given,
                    Project = isProject ? row.projectReference : null,
                };
            }
        }

        // Unlike Collectors.TreatiesOf, a pact counts beside a truce: it may be what was just agreed.
        private static IEnumerable<string> InForce(TIFactionState player, TIFactionState other)
        {
            if (other.HasTruce(player, false)) yield return TradeOffer.TreatyType.Truce.ToString();
            if (other.HasNAP(player, false)) yield return TradeOffer.TreatyType.NAP.ToString();
            if (player.intelSharingFactions.Contains(other)) yield return TradeOffer.TreatyType.Intel.ToString();
        }

        private static Deal DealOn(DiplomacyController window, TIFactionState other)
        {
            DiplomacyTableListItem treaty = window.aiTableTreatyItem;
            return new Deal
            {
                Faction = new Ref { Id = (int)other.ID, Name = Collectors.FactionName(other) },
                Give = RowsOf(window.playerTableItemsContent, false).Select(ItemOf).Where(i => i != null).ToList(),
                Get = RowsOf(window.aiTableItemsContent, false).Select(ItemOf).Where(i => i != null).ToList(),
                // EvaluateTrade reads both from the other faction's side only: they stand on both.
                Treaty = treaty.gameObject.activeSelf && treaty.treaty != TradeOffer.TreatyType.None ? treaty.treaty.ToString() : null,
                ExchangeIntel = window.aiTableExchangeIntelItem.gameObject.activeSelf,
                ImprovesRelations = window.aiTableHateReductionItem.gameObject.activeSelf,
            };
        }

        // The window has a row for everything that could be traded, and switches on those that are on the table.
        private static IEnumerable<DiplomacyTableListItem> RowsOf(GameObject side, bool alsoOff)
        {
            Transform rows = side.transform;
            for (int i = 0; i < rows.childCount; i++)
            {
                Transform row = rows.GetChild(i);
                if (alsoOff || row.gameObject.activeSelf) yield return row.GetComponent<DiplomacyTableListItem>();
            }
        }

        // Named as LoadBankValues does. Null for what is not on one side, and for a resource with no amount.
        private static DealItem ItemOf(DiplomacyTableListItem row)
        {
            switch (row.itemType)
            {
                case TradeItemType.Resource:
                    float amount;
                    // In the player's culture, as DiplomacyController.EvaluateTrade reads it.
                    if (!float.TryParse(row.quantitySendInput.text, NumberStyles.Float | NumberStyles.AllowThousands,
                        NumberFormatInfo.CurrentInfo, out amount) || !(amount > 0) || float.IsInfinity(amount)) return null;
                    return new DealItem { Kind = "resource", Name = row.factionResource.ToString(), Amount = amount };
                case TradeItemType.Org:
                    return new DealItem { Kind = "org", Name = JsonText.Clean(row.orgReference.displayName), Id = (int)row.orgReference.ID };
                case TradeItemType.Hab:
                    return new DealItem { Kind = "hab", Name = JsonText.Clean(row.habReference.displayName), Id = (int)row.habReference.ID };
                case TradeItemType.Project:
                    return new DealItem { Kind = "project", Name = JsonText.Clean(row.projectReference.displayName) };
                default:
                    return null;
            }
        }

        // The game books a refund without a label, and RecordTransaction then makes a number of the call stack.
        // Only of the moment of closing: other things without a label may follow as soon as time runs again.
        private static List<double> GainsAt(TIFactionState player, DateTime when)
        {
            var gains = new List<double>();
            foreach (string label in player.Transactions.Keys.ToArray())
            {
                int number;
                // RecordTransaction makes the text with Int32.ToString(), so in the player's culture.
                if (!int.TryParse(label, NumberStyles.Integer, NumberFormatInfo.CurrentInfo, out number)) continue;
                List<TIFactionState.Transaction> rows = player.Transactions[label];
                for (int i = rows.Count - 1; i >= 0 && rows[i].Date.ExportTime() >= when; i--)
                {
                    if (rows[i].Date.ExportTime() == when && rows[i].Resource == FactionResource.Influence && rows[i].Amount > 0) gains.Add(rows[i].Amount);
                }
            }
            return gains;
        }

        // What ProcessTrade has booked since then, without the `before` rows that were there already.
        private static Dictionary<string, double> Booked(TIFactionState player, string label, DateTime since, int before)
        {
            var sums = new Dictionary<string, double>();
            int count = RowsSince(player, label, since) - before;
            if (count <= 0) return sums;
            List<TIFactionState.Transaction> rows = player.Transactions[label];
            for (int i = rows.Count - count; i < rows.Count; i++)
            {
                string resource = rows[i].Resource.ToString();
                double sum;
                sums.TryGetValue(resource, out sum);
                sums[resource] = sum + Math.Abs(rows[i].Amount);
            }
            return sums;
        }

        private static int RowsSince(TIFactionState player, string label, DateTime since)
        {
            if (!player.Transactions.ContainsKey(label)) return 0;
            List<TIFactionState.Transaction> rows = player.Transactions[label];
            int count = 0;
            while (count < rows.Count && rows[rows.Count - 1 - count].Date.ExportTime() >= since) count++;
            return count;
        }
    }
}
