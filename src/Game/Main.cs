using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.CompilerServices;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;
using UnityEngine;
using UnityModManagerNet;

namespace TerraInvictaAdvisor
{
    // Entry point for Unity Mod Manager. An exception that leaves a callback can break the game or
    // other mods, so each one catches everything.
    //
    // A game update can remove a member. The method that names it then fails when it is compiled, before its first
    // line. So a callback names nothing of the game or of Unity itself: it calls a method that is never inlined.
    public static class Main
    {
        private const string SnapshotFile = "snapshot.dat";
        private const string OddsFile = "odds.dat";
        private const string ScreenFile = "screen.dat";
        private const string LogFile = "log.dat";
        private const double BudgetMs = 2;
        private const double IntervalMs = 5000;

        // The snapshot is spread over many frames and then waits, so it is too old to say what the player looks
        // at. That goes into a small file of its own.
        private const double ScreenIntervalMs = 1000;

        // The game drops a message with its report when 60 newer ones have come, for whichever faction.
        private const double LogIntervalMs = 1000;
        private const double StuckMs = 300000;

        // Must not say why: that would tell the player what the game is doing.
        private const string StuckNotice = "Paused. If this lasts, restart the game to resume.";

        private static readonly Stopwatch Clock = Stopwatch.StartNew();
        private static readonly CampaignIdentity Campaign = new CampaignIdentity();

        // Kept, because passing the methods themselves would allocate delegates on every frame.
        private static readonly Func<object> Identity = CurrentIdentity;
        private static readonly Func<int> DateAtLoad = PrivateState.StoredDateNumber;
        private static readonly Func<IEnumerator<object>> StartSnapshot = StartSnapshotPass;
        private static readonly Action SnapshotDone = QueueSnapshot;
        private static readonly Action<Exception> PassFailed = NotePassFailure;
        private static readonly Func<IEnumerator<object>> StartScreen = StartScreenPass;
        private static readonly Action ScreenDone = QueueScreen;
        private static readonly Action<Exception> ScreenFailed = NoteScreenFailure;

        // For a part that is left out. Unlike NoteFailure it is not the "last error": the pass goes on.
        internal static readonly Action<string, Exception> LogFailure = AddFailure;

        private static readonly Func<IEnumerator<object>> StartLog = StartLogPass;
        private static readonly Action LogDone = QueueLog;
        private static readonly Action<Exception> LogFailed = NoteLogFailure;

        private static UnityModManager.ModEntry.ModLogger log;
        private static FailureLog failures;
        private static string modVersion;
        private static string folder;

        // Null while the mod is off.
        private static SnapshotWriter writer;
        private static GatedPasses passes;
        private static PassRunner snapshotRunner;
        private static PassRunner screenRunner;
        private static PassRunner logRunner;
        private static OddsPass oddsPass;
        private static StepTimes times;

        // Kept while the mod is off, so that it still knows the factions of an earlier campaign.
        private static WorkerGate<TIFactionState> gate;

        private static SnapshotDoc snapshot; // The pass in progress.
        private static ScreenDoc screen; // The pass in progress.
        private static LogMemory logMemory; // Of the last session. Kept while the mod is off.
        private static TradeWatch trades; // Of the last session.
        private static string lastFailure;

        // New for each campaign load and each change of the player's faction. Null outside a campaign.
        // Turning the mod off and on again keeps it, if the campaign is still loaded.
        public static string Session
        {
            get { return Campaign.Session; }
        }

        public static bool Load(UnityModManager.ModEntry modEntry)
        {
            try
            {
                SetUp(modEntry);
                return true;
            }
            catch (Exception e)
            {
                try
                {
                    modEntry.Logger.LogException(e);
                }
                catch (Exception)
                {
                    // Without a log there is nowhere to report this.
                }
                return false;
            }
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void SetUp(UnityModManager.ModEntry modEntry)
        {
            log = modEntry.Logger;
            failures = new FailureLog(log.Error);
            modVersion = modEntry.Info.Version;
            folder = Path.Combine(Application.persistentDataPath, "TerraInvictaAdvisor");
            modEntry.OnToggle = OnToggle;
            modEntry.OnUpdate = OnUpdate;
            modEntry.OnGUI = OnGUI;
            modEntry.OnUnload = OnUnload;
        }

        // The mod loader also calls this after Load, to turn the mod on.
        private static bool OnToggle(UnityModManager.ModEntry modEntry, bool value)
        {
            try
            {
                Stop();
                if (value) Start();
                return true;
            }
            catch (Exception e)
            {
                NoteFailure("Turning the mod " + (value ? "on" : "off"), e);
                return !value;
            }
        }

        private static bool OnUnload(UnityModManager.ModEntry modEntry)
        {
            try
            {
                Stop();
            }
            catch (Exception e)
            {
                NoteFailure("Unloading", e);
            }
            return true;
        }

        private static void OnUpdate(UnityModManager.ModEntry modEntry, float deltaTime)
        {
            try
            {
                if (passes != null) Update();
            }
            catch (Exception e)
            {
                NoteFailure("Update", e);
            }
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void Update()
        {
            // Not behind the gate, which can stay closed after a load while time runs.
            Campaign.Watch(GameControl.loadcycle100, DateAtLoad);
            passes.Tick();
        }

        private static void OnGUI(UnityModManager.ModEntry modEntry)
        {
            try
            {
                DrawPanel();
            }
            catch (Exception e)
            {
                NoteFailure("Settings panel", e);
            }
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void DrawPanel()
        {
            // Read once: the writer thread changes them. Always three labels, because Unity
            // requires the same number in the layout and the repaint event.
            DateTime? written = writer == null ? null : writer.LastWriteUtc(SnapshotFile);
            string error = (writer == null ? null : writer.LastError) ?? lastFailure;
            GUILayout.Label("Last write: " + (written.HasValue
                ? written.Value.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture)
                : "none yet"));
            GUILayout.Label("Last error: " + (error ?? "none"));
            GUILayout.Label(passes != null && passes.IsStuck ? StuckNotice : "");
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void Start()
        {
            lastFailure = null;
            string missing = PrivateState.MissingFields();
            if (missing != null) failures.Add("This version of the game has no " + missing);
            if (gate == null) gate = GameThreads.CreateGate();
            gate.Resume(PrivateState.NothingPlannedYet());
            writer = new SnapshotWriter(folder);
            Func<double> clockMs = () => Clock.Elapsed.TotalMilliseconds;
            times = new StepTimes(clockMs, BudgetMs);
            oddsPass = new OddsPass(clockMs, times, Identity, odds => writer.Enqueue(OddsFile, odds, odds.Errors),
                e => NoteFailure("Odds sweep", e));
            snapshotRunner = new PassRunner(clockMs, BudgetMs, IntervalMs);
            screenRunner = new PassRunner(clockMs, BudgetMs, ScreenIntervalMs, IntervalMs);
            logRunner = new PassRunner(clockMs, BudgetMs, LogIntervalMs, IntervalMs);
            if (logMemory != null) logMemory.Resume();
            passes = new GatedPasses(gate.IsOpen, RunPasses, AbandonPasses, clockMs, StuckMs, () => failures.Add(StuckNotice));
        }

        private static void RunPasses()
        {
            double began = Clock.Elapsed.TotalMilliseconds;
            // First, because it is short and has to be fresh. The others get what is left of the time.
            screenRunner.Tick(Identity, StartScreen, ScreenDone, ScreenFailed);
            logRunner.BudgetMs = BudgetMs - screenRunner.LastTickMs;
            logRunner.Tick(Identity, StartLog, LogDone, LogFailed);
            snapshotRunner.BudgetMs = logRunner.BudgetMs - logRunner.LastTickMs;
            snapshotRunner.Tick(Identity, StartSnapshot, SnapshotDone, PassFailed);
            oddsPass.Tick(snapshotRunner.BudgetMs - snapshotRunner.LastTickMs);
            times.Note("odds", oddsPass.LastTickMs); // The whole frame: usually one step, or a few short ones.
            times.Note("frame", Clock.Elapsed.TotalMilliseconds - began);
            LogTimes();
        }

        // A player reads these lines to see what a stutter came from: one when steps were over the budget, which is
        // rate-limited, and one for each trade window, when it has closed.
        private static void LogTimes()
        {
            string over = times.TakeOverBudget();
            if (over != null)
            {
                log.Log("Steps longer than " + BudgetMs.ToString(CultureInfo.InvariantCulture)
                    + " ms since the last such line, the longest of each part in ms: " + over);
            }
            if (trades == null || !trades.HasClosed) return;
            trades.HasClosed = false;
            log.Log("Longest step since the last such line, in ms: " + times.TakeLongest());
        }

        private static void AbandonPasses()
        {
            screenRunner.Abandon(ScreenFailed);
            screen = null;
            logRunner.Abandon(LogFailed);
            snapshotRunner.Abandon(PassFailed);
            snapshot = null;
            oddsPass.Abandon();
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void Stop()
        {
            passes = null;
            snapshotRunner = null;
            screenRunner = null;
            logRunner = null;
            oddsPass = null;
            times = null;
            snapshot = null;
            screen = null;
            trades = null; // It would not know what happened in an open window while the mod is off.
            Campaign.StopWatching();
            SnapshotWriter old = writer;
            writer = null;
            if (old != null) old.Dispose();
        }

        private static object CurrentIdentity()
        {
            // VisualizerLoader.CompleteInitVisualizer sets this flag at the very end of loading.
            GameControl control = GameControl.loadcycle100 ? GameControl.control : null;
            if (control == null) return Campaign.For(null, null);
            return Campaign.For(GameStateManager.GlobalValues(), control.activePlayer);
        }

        private static IEnumerator<object> StartSnapshotPass()
        {
            snapshot = new SnapshotDoc
            {
                ModVersion = modVersion,
                GameVersion = Application.version,
                Session = Session,
                SessionStartDate = Campaign.StartDate,
            };
            return Collectors.Snapshot(GameControl.control.activePlayer, snapshot, times);
        }

        private static void QueueSnapshot()
        {
            SnapshotDoc done = snapshot;
            snapshot = null; // The writer's thread owns it now.
            writer.Enqueue(SnapshotFile, done, done.Errors);

            string writeError = writer.LastError;
            if (writeError != null) failures.Add("Writing " + writeError);
        }

        private static void NotePassFailure(Exception e)
        {
            snapshot = null;
            NoteFailure("Snapshot pass", e);
        }

        private static IEnumerator<object> StartScreenPass()
        {
            screen = new ScreenDoc { Session = Session, GameDate = Collectors.CurrentDate() };
            return Collectors.Screen(GameControl.control.activePlayer, screen, TradesOf(Session), times);
        }

        private static void QueueScreen()
        {
            ScreenDoc done = screen;
            screen = null; // The writer's thread owns it now.
            writer.Enqueue(ScreenFile, done, done.Errors);
        }

        private static void NoteScreenFailure(Exception e)
        {
            screen = null;
            NoteFailure("Screen pass", e);
        }

        private static IEnumerator<object> StartLogPass()
        {
            if (logMemory == null || logMemory.Session != Session) logMemory = new LogMemory(Session);
            return times.Watch("log", Collectors.Log(GameControl.control.activePlayer, logMemory, TradesOf(Session)));
        }

        private static TradeWatch TradesOf(string session)
        {
            if (trades == null || trades.Session != session) trades = new TradeWatch(session);
            return trades;
        }

        private static void QueueLog()
        {
            double now = Clock.Elapsed.TotalMilliseconds;
            if (!logMemory.IsDue(now, writer.HasFailed(LogFile))) return;
            LogDoc doc = logMemory.Document(modVersion, Collectors.CurrentCampaignId(), Collectors.CurrentDate(), now);
            writer.Enqueue(LogFile, doc, doc.Errors);
        }

        private static void NoteLogFailure(Exception e)
        {
            NoteFailure("Log pass", e);
        }

        // For what is wrong without an exception. FailureLog writes each note once.
        internal static void LogNote(string note)
        {
            failures.Add(note);
        }

        private static void AddFailure(string what, Exception e)
        {
            try
            {
                failures.Add(what, e);
            }
            catch (Exception)
            {
                // There is nowhere left to report this.
            }
        }

        // Called from the catch-alls, so it must not throw.
        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void NoteFailure(string what, Exception e)
        {
            try
            {
                lastFailure = what + ": " + e.GetType().Name;
                failures.Add(what, e);
            }
            catch (Exception)
            {
                // There is nowhere left to report this.
            }
        }
    }
}
