using System;
using System.Collections.Generic;
using System.Linq;

namespace TerraInvictaAdvisor.Core
{
    // What happened to the player, from several lists of the game that overlap.
    public sealed class EventLog
    {
        // By the template of the game's message. It says what happened, not to whom: some of these go to
        // every faction. The outcomes of the player's own missions are left to the mission log.
        private static readonly Dictionary<string, string> Kinds = new Dictionary<string, string>
        {
            { "LogMyControlPointCrackedDown", "crackdown" },
            { "LogCrackdownExpires", "crackdown_over" },
            { "LogControlPointDefenseExpires", "defense_over" },
            { "LogHabDefendInterestEnds", "defense_over" },
            { "LogMyControlPointPurged", "control_point_lost" },
            { "LogCPDominated", "control_point_surrendered" },
            { "LogLoyaltySwitch", "control_point_gained" },
            { "LogControlPointAdded", "control_point_added" },
            { "LogControlPointReduction", "control_point_removed" },
            { "LogControlConsolidated", "executive_consolidated" },
            { "LogCoup", "coup" },
            { "LogRevolution", "revolution" },
            { "LogRegimeChange", "regime_change" },
            { "LogEnemyMissionFailure", "enemy_mission_failed" },
            { "LogMyCouncilorDetained", "councilor_detained" },
            { "LogMyCouncilorReleased", "councilor_released" },
            { "LogMyCouncilorAssassinated", "councilor_killed" },
            { "LogMyCouncilorKilledOnMission", "councilor_killed" },
            { "LogCouncilorKilledInAttack", "councilor_killed" },
            { "LogInvoluntaryCouncilorDismissal", "councilor_left" },
            { "LogEnemyCouncilorKilledOnMissionTargetingMe", "enemy_councilor_killed" },
            { "LogIPassivelyCapturedACouncilor", "enemy_councilor_captured" },
            { "LogSpyDiscovered", "spy_found" },
            { "LogSpyLost", "spy_lost" },
            { "LogMyOrgStolen", "org_lost" },
            { "LogFactionOrgStolen", "org_lost" },
            { "LogMyTechSabotaged", "project_sabotaged" },
            { "LogMyTechStolen", "project_stolen" },
            { "LogSpaceFacilityBombed", "space_facility_sabotaged" },
            { "LogMyHabAssaultInitiated", "hab_assaulted" },
            { "LogHabAssaultFailed", "hab_assault_failed" },
            { "LogOurHabControlled", "hab_lost" },
            // No caller of this one was found in game version 1.0.65.
            { "LogMySectorStolen", "hab_sector_lost" },
            { "LogInitiateOrbitalBombardment", "bombardment" },
            // LogHabFounded goes to the founder only. This one goes to the player who detects the hab.
            { "LogHumanHabDetected", "rival_hab_detected" },
            { "LogHabAcquired", "hab_captured" },
            { "LogHabDefected", "hab_defected" },
            { "LogHabDestroyed", "hab_destroyed" },
            { "LogOurHabDestroyed", "hab_destroyed" },
            { "LogOurHabModuleDestroyed", "hab_module_destroyed" },
            { "LogOurCriticalHabModuleDestroyed", "hab_module_destroyed" },
            { "LogOurShipChangedSides", "ship_changed_sides" },
            { "LogShipDestroyedInStrat", "ship_destroyed" },
            // The game sends a sighting on Earth only to a faction that detects it.
            { "LogAbductions", "alien_abductions" },
            { "LogXenoformMission", "xenoforming" },
            { "LogXenoformingDetected", "xenoforming" },
            { "LogEnthrallPublic", "alien_activity" },
            { "LogEnthrallElites", "alien_activity" },
            { "LogEnthrallOrg", "alien_activity" },
            { "LogTerrorize", "alien_activity" },
            { "LogAlienCouncilorDetected", "alien_activity" },
            { "LogAlienFaunaArmySpawned", "alien_activity" },
            { "LogAlienArmySpawned", "alien_activity" },
            { "LogAlienFacilityDetected", "alien_activity" },
            { "LogAlienFacilityAssaulted", "alien_activity" },
            { "LogAlienFacilityBombed", "alien_activity" },
            { "LogAlienCrashdown", "alien_activity" },
            { "LogUFOLanding", "alien_activity" },
            { "LogUFOLandingAssaulted", "alien_activity" },
            { "LogUFOLandingBombed", "alien_activity" },
        };

        private readonly List<KeyValuePair<DateTime, ToldEvent>> events = new List<KeyValuePair<DateTime, ToldEvent>>();

        // How often each event was in each source, and how often `events` has it.
        private readonly Dictionary<string, int> seen = new Dictionary<string, int>();
        private readonly Dictionary<string, int> kept = new Dictionary<string, int>();

        // Null: not an event that is exported.
        public static string KindOf(string templateName)
        {
            string kind;
            return templateName != null && Kinds.TryGetValue(templateName, out kind) ? kind : null;
        }

        // For log.dat, which has every message.
        public static string LogKindOf(string templateName)
        {
            if (string.IsNullOrEmpty(templateName)) return "other";
            // The game adds an ending for missions that are free, repeated or done by a spy.
            if (templateName.StartsWith("LogMissionOutcome", StringComparison.Ordinal)) return "mission";
            if (templateName == "AlertNarrativeEvent") return "choice";
            if (templateName == "LogNarrativeEventResolution") return "choice_result";
            return KindOf(templateName) ?? "other";
        }

        // `outcome`: name of the game's TIMissionOutcome. The game sets it for operations of armies and assaults on
        // habs as well, where no screen tells a critical success from another.
        public static string LogOutcome(string kind, string outcome)
        {
            return kind == "mission" && outcome != "None" ? outcome : null;
        }

        // The news and a log of the summary panel can both have the same event. Two equal ones in one source
        // are two events, such as two equal modules destroyed at once.
        public void Add(string source, DateTime when, ToldEvent record)
        {
            string key = when.Ticks + "|" + record.Kind + "|" + record.Text;
            int count = CountOf(seen, source + "|" + key) + 1;
            seen[source + "|" + key] = count;
            if (count <= CountOf(kept, key)) return;
            kept[key] = count;
            events.Add(new KeyValuePair<DateTime, ToldEvent>(when, record));
        }

        private static int CountOf(Dictionary<string, int> counts, string key)
        {
            int count;
            return counts.TryGetValue(key, out count) ? count : 0;
        }

        // The report of an event, from every message that could be the event's own. Null if they differ.
        public static string OnlyText(IEnumerable<string> texts)
        {
            string[] different = texts.Distinct().Take(2).ToArray();
            return different.Length == 1 ? different[0] : null;
        }

        public List<ToldEvent> Newest(int limit)
        {
            // OrderByDescending keeps the order of equal ones.
            return events.OrderByDescending(e => e.Key).Take(limit).Select(e => e.Value).ToList();
        }
    }
}
