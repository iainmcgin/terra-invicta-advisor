using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // Room for the news, which keeps alien activity for years, beside the logs.
        private const int ListedEvents = 60;

        // NotificationScreenController.SetNewsList shows no more.
        private const int ShownNews = 30;

        // What the game told the player, from the logs of its summary panel and from its news feed. A log has
        // room for 60 messages of all factions, so the news can go further back. The text was made when
        // the event happened.
        private static IEnumerator<object> Events(TIFactionState player, SnapshotDoc doc)
        {
            NotificationSummaryItem[] logged = Reads.OrNull(() => LoggedEvents(GameStateManager.NotificationQueue()));
            NotificationSummaryItem[] news = Reads.OrNull(
                () => GameStateManager.NotificationQueue().notificationSummaryQueue.ToArray());
            NotificationQueueItem[] messages = Reads.OrNull(() => GameStateManager.NotificationQueue().notificationQueue.ToArray());
            if (logged == null || news == null || messages == null)
            {
                doc.Errors.Add("the events could not be read");
                yield break;
            }
            yield return null;

            var events = new EventLog();
            foreach (NotificationSummaryItem item in logged)
            {
                // As in the mission log: the queues hold the messages of every faction.
                if (Reads.Holds(() => item.summaryLogFactions.Contains(player))) AddEvent(player, item, messages, "log", events, doc);
                yield return null;
            }

            int shown = 0;
            foreach (NotificationSummaryItem item in news)
            {
                if (shown >= ShownNews) break;
                if (Reads.Holds(() => item.newsFeedFactions.Contains(player)))
                {
                    shown++;
                    AddEvent(player, item, messages, "news", events, doc);
                }
                yield return null;
            }
            doc.Events = events.Newest(ListedEvents);
        }

        private static NotificationSummaryItem[] LoggedEvents(TINotificationQueueState queue)
        {
            return queue.panelSummaryQueue[SummaryCategory.Missions]
                .Concat(queue.panelSummaryQueue[SummaryCategory.EarthEvents])
                .Concat(queue.panelSummaryQueue[SummaryCategory.SpaceEvents])
                .Concat(queue.panelSummaryQueue[SummaryCategory.Bombardment]).ToArray();
        }

        private static void AddEvent(TIFactionState player, NotificationSummaryItem item, NotificationQueueItem[] messages,
            string source, EventLog events, SnapshotDoc doc)
        {
            string kind = Reads.OrNull(() => EventLog.KindOf(item.templateName));
            if (kind == null) return;
            var record = new ToldEvent { Kind = kind };
            var read = new RecordReads(record, doc.Errors);
            DateTime when = read.Required("date", () => item.dateTime.ExportTime());
            record.Date = read.Required("date", () => Written(item.dateTime));
            record.Text = read.Required("text", () => ScreenValues.OneLine(JsonText.Clean(item.itemSummary)));
            record.Report = Reads.OrNull(() => ReportOf(player, item, messages));
            if (!read.Broken) events.Add(source, when, record);
        }
    }
}
