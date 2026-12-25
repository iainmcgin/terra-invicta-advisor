using System;
using System.Collections.Generic;
using System.Linq;
using PavonisInteractive.TerraInvicta;
using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor
{
    // Computes the chances that the mission screen shows for the player's own councilors. Call it
    // only during the mission phase. docs/visibility.md, "Odds file", gives the members.
    //
    // The game runs between two steps, so each one checks again that its objects still exist. The
    // targets and spends of a mission are read once: OddsPass discards the sweep when the player
    // does something that changes them.
    internal static class OddsSource
    {
        // The most calls to GetSuccessChance in one sweep. Chosen, not measured, to leave room for a late campaign:
        // a sweep early in one took 10,872.
        public const int Cap = 20000;

        private sealed class Offer
        {
            public int Pair; // The index in OddsResults.
            public TICouncilorState Councilor;
            public TIMissionTemplate Mission;
            public TIGameState[] Targets;
            public double?[] Spends; // By SpendLevel.
        }

        // `noteFailure` is for the log: the document says only what is missing.
        public static IEnumerator<object> Sweep(TIFactionState player, OddsDoc doc, Action<Exception> noteFailure)
        {
            var results = new OddsResults(doc, Cap, ChanceShown, noteFailure);
            var offers = new List<Offer>(); // By OddsStep.Pair.
            var councilorRefs = new TemporaryRefs<TIGameState>(t => Collectors.CouncilorRef(player, (TICouncilorState)t),
                t => Collectors.PlaceOf(player, (TICouncilorState)t));

            TICouncilorState[] councilors = Reads.List("the list of your councilors", () => player.councilors.ToArray(), doc.Errors);
            foreach (TICouncilorState councilor in councilors)
            {
                TIMissionTemplate[] missions = Reads.List("the missions of one of your councilors",
                    () => MissionsOf(player, councilor), doc.Errors);
                yield return null;

                foreach (TIMissionTemplate mission in missions)
                {
                    Offer offer = OfferOf(player, councilor, mission, councilorRefs, results, doc, noteFailure);
                    yield return null;
                    if (offer == null) continue;

                    offers.Add(offer);
                    for (int i = 0; i < offer.Targets.Length; i++)
                    {
                        TIGameState target = offer.Targets[i];
                        results.NameTarget(offer.Pair, i,
                            () => !TIGameState.Valid(target) ? null
                                : target is TICouncilorState ? councilorRefs.For(target) : Collectors.TargetRef(player, target));
                        yield return null;
                    }
                }
            }

            foreach (OddsStep step in results.Steps())
            {
                Offer offer = offers[step.Pair];
                TIGameState target = offer.Targets[step.Target];
                // A step that is not evaluated is reported as missing.
                if (Reads.Holds(() => TIGameState.Valid(target) && CanTakeMissions(player, offer.Councilor)))
                {
                    float spend = (float)offer.Spends[(int)step.Level].Value;
                    results.Evaluate(step, () => ChanceOf(offer.Mission, offer.Councilor, target, spend));
                }
                yield return null;
            }

            foreach (object step in results.Finish()) yield return step;
        }

        // An inactive councilor has no missions to take, and GetSuccessChance would return 0.
        private static bool CanTakeMissions(TIFactionState player, TICouncilorState councilor)
        {
            return TIGameState.Valid(councilor) && councilor.faction == player && councilor.active;
        }

        private static TIMissionTemplate[] MissionsOf(TIFactionState player, TICouncilorState councilor)
        {
            // The arguments of CouncilorMissionCanvasController.UpdateCouncilorActionBar.
            return CanTakeMissions(player, councilor)
                ? councilor.GetPossibleMissionList(true, true, true, null, false).ToArray()
                : new TIMissionTemplate[0];
        }

        // Null when the mission's button would be disabled, when the mission is skipped, and when it
        // cannot be read. The last is an error. It may name the mission: the screen has a button for it either way.
        private static Offer OfferOf(TIFactionState player, TICouncilorState councilor, TIMissionTemplate mission,
            TemporaryRefs<TIGameState> councilorRefs, OddsResults results, OddsDoc doc, Action<Exception> noteFailure)
        {
            string label = "mission " + mission.dataName + " by one of your councilors";
            try
            {
                if (!CanTakeMissions(player, councilor)) throw new InvalidOperationException("The councilor is gone.");
                Ref who = Collectors.CouncilorRef(player, councilor);
                label = "mission " + mission.dataName + " by councilor " + who.Name;

                if (!mission.CanAfford(councilor.faction, councilor)) return null;
                if (IsVictoryMission(mission))
                {
                    doc.SkippedMissions.Add(SkippedBy(who, mission));
                    return null;
                }

                TIGameState[] targets = councilorRefs.UnidentifiedLast(
                    new List<TIGameState>(mission.GetValidTargets(councilor)).ToArray(), t => t is TICouncilorState);
                if (targets.Length == 0) return null;

                OddsMission offered = Offered(who, councilor, mission, noteFailure);
                return new Offer
                {
                    Pair = results.Add(offered, targets.Length),
                    Councilor = councilor,
                    Mission = mission,
                    Targets = targets,
                    Spends = offered.Spends,
                };
            }
            catch (Exception e)
            {
                doc.Errors.Add(label + " could not be read");
                noteFailure(e);
                return null;
            }
        }

        private static SkippedMission SkippedBy(Ref who, TIMissionTemplate mission)
        {
            return new SkippedMission
            {
                Councilor = who,
                Mission = mission.dataName,
                MissionName = JsonText.Clean(mission.displayName),
            };
        }

        // The mission with what it can cost the councilor.
        private static OddsMission Offered(Ref who, TICouncilorState councilor, TIMissionTemplate mission, Action<Exception> noteFailure)
        {
            bool hasCost = mission.cost != null && mission.cost.MeetsCondition(councilor);
            double? above;
            double?[] stepSpends = StepSpendsOf(mission, councilor, hasCost, noteFailure, out above);
            double?[] spends = SpendsOf(mission, councilor, hasCost, stepSpends, noteFailure);
            return new OddsMission
            {
                Councilor = who,
                Mission = mission.dataName,
                MissionName = JsonText.Clean(mission.displayName),
                Certain = !mission.ContestedMission,
                Resource = hasCost ? mission.cost.resourceType.ToString() : null,
                Spends = spends,
                StepSpends = stepSpends,
                SpendAboveStock = above,
            };
        }

        // TIMissionCondition_VictoryCondition can value fleets by simulated combat, which draws
        // random numbers. GetValidTargets evaluates it. GetPossibleMissionList and CanAfford do not.
        private static bool IsVictoryMission(TIMissionTemplate mission)
        {
            return mission.conditions != null && mission.conditions.Exists(c => c is TIMissionCondition_VictoryCondition);
        }

        // As CouncilorMissionCanvasController.UpdateResourcePanel sets up the slider. By slider step. Null
        // when the mission has no slider, or when its largest step could not be read. `above` is the next step's
        // cost if only the stock ends the slider there, and not MaxSliderSteps.
        private static double?[] StepSpendsOf(TIMissionTemplate mission, TICouncilorState councilor, bool hasCost,
            Action<Exception> noteFailure, out double? above)
        {
            above = null;
            if (!hasCost || !(mission.cost is TIMissionCost_Bonus)) return null;
            double? limit = OrUnknown(() => councilor.MaxSliderSteps(), noteFailure);
            double? payable = OrUnknown(() => councilor.CurrentMaxSliderSteps(mission, 1f, true, false), noteFailure);
            if (!limit.HasValue || !payable.HasValue) return null;
            double? maximum = Math.Max(0, Math.Min(limit.Value, payable.Value));
            if (maximum < limit) above = OrUnknown(() => mission.cost.GetCost((int)maximum.Value + 1, councilor, null), noteFailure);

            return Enumerable.Range(0, (int)maximum.Value + 1)
                .Select(step => OrUnknown(() => mission.cost.GetCost(step, councilor, null), noteFailure)).ToArray();
        }

        // By SpendLevel: those of the slider, or the fixed cost.
        private static double?[] SpendsOf(TIMissionTemplate mission, TICouncilorState councilor, bool hasCost,
            double?[] stepSpends, Action<Exception> noteFailure)
        {
            var spends = new double?[4];
            bool hasSlider = hasCost && mission.cost is TIMissionCost_Bonus;
            double? first = !hasCost ? 0 : OrUnknown(() => mission.cost.GetCost(0, councilor, null), noteFailure);
            for (SpendLevel level = SpendLevel.Zero; level <= SpendLevel.Quarter; level++)
            {
                if (level == SpendLevel.Zero || !hasSlider) spends[(int)level] = first;
                else if (stepSpends != null) spends[(int)level] = stepSpends[OddsPlan.SliderStep(level, stepSpends.Length - 1)];
            }
            return spends;
        }

        private static double? OrUnknown(Func<double> read, Action<Exception> noteFailure)
        {
            try
            {
                return read();
            }
            catch (Exception e)
            {
                noteFailure(e);
                return null;
            }
        }

        // The arguments of TIMissionResolution.GetSuccessChanceString.
        private static double ChanceOf(TIMissionTemplate mission, TICouncilorState councilor, TIGameState target, float spend)
        {
            return mission.resolutionMethod.GetSuccessChance(mission, councilor, target, spend, false);
        }

        // The cut of GetSuccessChanceString. The digits that it removes depend on hidden attributes of the target.
        private static double ChanceShown(double chance)
        {
            return ScreenValues.Hundredths(Utilities.VariableTruncate((float)chance, 2));
        }
    }
}
