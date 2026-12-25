using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // The ledger of the player's own faction. One label per step. docs/visibility.md, "Payments".
        private static IEnumerator<object> ReadLedger(TIFactionState player, LogMemory memory, List<string> errors)
        {
            string[] labels = Reads.OrNull(() => player.Transactions.Keys.Where(l => l != PaymentList.DailyIncome).ToArray());
            long state = 0;
            if (labels == null || !Reads.Holds(() => (state = StateOf(player, labels)) != 0))
            {
                Reads.ReportOnce("the payments could not be read", errors);
                yield break;
            }
            if (state == memory.PaymentsState) yield break;
            yield return null;

            var newest = new PaymentList();
            foreach (string label in labels)
            {
                if (!Reads.Holds(() => AddRows(player, label, newest)))
                {
                    Reads.ReportOnce("the payments could not be read", errors);
                    yield break;
                }
                yield return null;
            }
            memory.SetPayments(newest.ToList(), state);
        }

        // Changes with every new row. Never 0.
        private static long StateOf(TIFactionState player, string[] labels)
        {
            long state = 1;
            foreach (string label in labels)
            {
                List<TIFactionState.Transaction> rows = player.Transactions[label];
                if (rows.Count == 0) continue;
                unchecked
                {
                    state = (state * 31 + rows.Count) * 31 + rows[rows.Count - 1].Date.ExportTime().Ticks;
                }
            }
            return state == 0 ? 1 : state;
        }

        private static bool AddRows(TIFactionState player, string label, PaymentList newest)
        {
            string reason = PaymentList.ReasonOf(label, TemplateManager.Find<TIMissionTemplate>(label, true) != null);
            List<TIFactionState.Transaction> rows = player.Transactions[label]; // Oldest first.
            for (int i = rows.Count - 1; i >= 0; i--)
            {
                TIFactionState.Transaction row = rows[i];
                if (!newest.Add(row.Date.ExportTime(), reason, row.Resource.ToString(), row.Amount)) break;
            }
            return true;
        }

        // In the words of the contract, and in the order of IntelFactionRelationsGridItemController.SetListItem,
        // where a truce hides a pact.
        internal static List<string> TreatiesOf(TIFactionState player, TIFactionState faction)
        {
            var treaties = new List<string>();
            if (faction.HasTruce(player, false)) treaties.Add(TradeOffer.TreatyType.Truce.ToString());
            else if (faction.HasNAP(player, false)) treaties.Add(TradeOffer.TreatyType.NAP.ToString());
            if (player.intelSharingFactions.Contains(faction)) treaties.Add(TradeOffer.TreatyType.Intel.ToString());
            return treaties;
        }
    }
}
