using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    internal static partial class Collectors
    {
        // The game keeps 60 entries. The newest are what a plan for the next phase needs.
        private const int LoggedMissions = 30;

        // The mission log of the summary panel (NotificationScreenController.SetSummaryLogReport), newest
        // first. The game keeps it in the save, so nothing has to be recorded here.
        private static IEnumerator<object> MissionLog(TIFactionState player, SnapshotDoc doc)
        {
            NotificationSummaryItem[] log = Reads.OrNull(
                () => GameStateManager.NotificationQueue().panelSummaryQueue[SummaryCategory.Missions].ToArray());
            // With the whole text of each message, but only the last 60 of all kinds, and none after a save is
            // loaded.
            NotificationQueueItem[] messages = Reads.OrNull(() => GameStateManager.NotificationQueue().notificationQueue.ToArray());
            if (log == null || messages == null)
            {
                doc.Errors.Add("the mission log could not be read");
                yield break;
            }
            yield return null;

            doc.MissionLog = new List<MissionReport>();
            foreach (NotificationSummaryItem item in log)
            {
                if (doc.MissionLog.Count >= LoggedMissions) yield break;
                // The queue holds the messages of every faction. The game logs one if a faction that keeps
                // logs is among its readers, so ask for the player.
                if (!Reads.Holds(() => item.summaryLogFactions.Contains(player))) continue;
                AddReport(player, item, messages, doc);
                yield return null;
            }
        }

        private static void AddReport(TIFactionState player, NotificationSummaryItem item, NotificationQueueItem[] messages, SnapshotDoc doc)
        {
            var record = new MissionReport();
            var read = new RecordReads(record, doc.Errors);
            record.Date = read.Required("date", () => Written(item.dateTime));
            record.Text = read.Required("text", () => ScreenValues.OneLine(JsonText.Clean(item.itemSummary)));
            record.Outcome = read.Required("outcome",
                () => item.outcome == TIMissionOutcome.None ? null : item.outcome.ToString());
            record.Report = Reads.OrNull(() => ReportOf(player, item, messages));
            if (!read.Broken) doc.MissionLog.Add(record);
        }

        // Only a message that opened as an alert for the player (NotificationScreenController.UpdateNewsFeed):
        // the log itself shows one line. The results of automated missions never open one.
        private static string ReportOf(TIFactionState player, NotificationSummaryItem item, NotificationQueueItem[] messages)
        {
            if (item.templateName.EndsWith("_Permanent", StringComparison.Ordinal)) return null;
            // The line has only the day, so two purges in one nation have the same.
            DateTime when = item.dateTime.ExportTime();
            NotificationQueueItem[] same = messages.Where(m => m.templateName == item.templateName
                && m.itemSummary == item.itemSummary && m.dateTime.ExportTime() == when).ToArray();
            string report = EventLog.OnlyText(same.Select(m => m.itemDetail));
            return report != null && same.Any(m => m.alertFactions.Contains(player)) ? ScreenValues.OneLine(JsonText.Clean(report)) : null;
        }
    }
}
