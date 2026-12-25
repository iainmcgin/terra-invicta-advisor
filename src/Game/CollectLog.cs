using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // Everything that the game's summary panel and news feed have for the player now, for log.dat. The
        // conditions are those of the mission log and the events. docs/visibility.md, "Log file".
        internal static IEnumerator<object> Log(TIFactionState player, LogMemory memory, TradeWatch trades)
        {
            var errors = new List<string>();
            NotificationSummaryItem[] logged = Reads.OrNull(() => LoggedEvents(GameStateManager.NotificationQueue())
                .Concat(LoggedSightings(GameStateManager.NotificationQueue())).ToArray());
            NotificationSummaryItem[] news = Reads.OrNull(
                () => GameStateManager.NotificationQueue().notificationSummaryQueue.ToArray());
            NotificationQueueItem[] messages = Reads.OrNull(() => GameStateManager.NotificationQueue().notificationQueue.ToArray());
            memory.Begin(TITimeState.Now().ExportTime());
            TradeWatch.Finished[] made = trades.ToLog;
            foreach (TradeWatch.Finished trade in made) Remember(trade, memory);
            IEnumerator<object> payments = ReadLedger(player, memory, errors);
            while (payments.MoveNext()) yield return null;

            if (logged == null || news == null || messages == null)
            {
                errors.Add("the log could not be read");
                IEnumerator<object> nothing = memory.Finish(errors, false);
                while (nothing.MoveNext()) yield return null;
                trades.Logged(made.Length);
                yield break;
            }
            yield return null;

            foreach (NotificationSummaryItem item in logged)
            {
                if (Reads.Holds(() => item.summaryLogFactions.Contains(player))) Remember(player, item, messages, "log", memory, errors);
                yield return null;
            }

            int shown = 0;
            foreach (NotificationSummaryItem item in news)
            {
                if (shown >= ShownNews) break;
                if (Reads.Holds(() => item.newsFeedFactions.Contains(player)))
                {
                    shown++;
                    Remember(player, item, messages, "news", memory, errors);
                }
                yield return null;
            }
            IEnumerator<object> rest = memory.Finish(errors);
            while (rest.MoveNext()) yield return null;
            trades.Logged(made.Length);
        }

        // Of councilors on the map. As the game itself does, ask for the list first: a save can be without it.
        private static IEnumerable<NotificationSummaryItem> LoggedSightings(TINotificationQueueState queue)
        {
            return queue.panelSummaryQueue.ContainsKey(SummaryCategory.CouncilorSightings)
                ? queue.panelSummaryQueue[SummaryCategory.CouncilorSightings] : Enumerable.Empty<NotificationSummaryItem>();
        }

        private static void Remember(TIFactionState player, NotificationSummaryItem item, NotificationQueueItem[] messages,
            string source, LogMemory memory, List<string> errors)
        {
            try
            {
                memory.Add(source, item.dateTime.ExportTime(), item.templateName, item.itemSummary, () => EntryOf(item),
                    () => Reads.OrNull(() => ReportOf(player, item, messages)));
            }
            catch (Exception e)
            {
                Reads.ReportOnce("a line of the log could not be read", errors);
                Main.LogFailure("a line of the log could not be read", e);
            }
        }

        private static void Remember(TradeWatch.Finished trade, LogMemory memory)
        {
            // With the number, because the same trade can be made twice while time stands still.
            string text = Deals.Text(trade.Trade.Deal, trade.Trade.Completed);
            memory.Add("trade", trade.When, "trade", trade.Number.ToString(CultureInfo.InvariantCulture) + text, () => new LogEntry
            {
                Date = trade.When.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture),
                Kind = "trade",
                Text = text,
                Trade = trade.Trade,
            }, () => null);
        }

        private static LogEntry EntryOf(NotificationSummaryItem item)
        {
            string text = ScreenValues.OneLine(JsonText.Clean(item.itemSummary));
            if (string.IsNullOrEmpty(text)) throw new InvalidOperationException("The message has no text.");
            string kind = EventLog.LogKindOf(item.templateName);
            return new LogEntry
            {
                Date = Written(item.dateTime),
                Kind = kind,
                Text = text,
                Outcome = EventLog.LogOutcome(kind, item.outcome.ToString()),
            };
        }
    }
}
