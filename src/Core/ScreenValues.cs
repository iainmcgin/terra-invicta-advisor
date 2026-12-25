using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace TerraInvictaAdvisor.Core
{
    // Values as the game's screens show them, where the game's own number says more or something else.
    public static class ScreenValues
    {
        // GeneralControlsController.RefreshAlienThreatPanel compares single-precision numbers.
        private static readonly float[] LightRatios = { 0.2f, 0.4f, 0.6f, 0.8f, 1f };

        // Lights lit on the alien threat panel. All of them when the aliens have a war goal against the player.
        public static int ThreatLights(float hate, float hateAtWar, bool warGoal)
        {
            float ratio = warGoal ? 1f : hate / hateAtWar;
            int lit = 0;
            foreach (float needed in LightRatios)
            {
                if (ratio >= needed) lit++;
            }
            return lit;
        }

        // The number in the text of TINationState.SustainabilityValueForDisplay. "9.9+" and "9.99+"
        // are constants there. TIUtilities.FormatSmallNumber makes any other text with
        // NumberFormatInfo.CurrentInfo, so it can have a decimal comma. NumberStyles.Float accepts
        // no thousands separator: the wrong one throws, where ignoring it would turn 9,9 into 99.
        public static double Sustainability(string shown)
        {
            return shown.EndsWith("+", StringComparison.Ordinal)
                ? double.Parse(shown.Substring(0, shown.Length - 1), NumberStyles.Float, CultureInfo.InvariantCulture)
                : double.Parse(shown, NumberStyles.Float, NumberFormatInfo.CurrentInfo);
        }

        // Text that Int32.ToString or the format F0 made. No separator is accepted: a number in another form
        // throws, because a guess would be a wrong limit.
        public static double WholeAmount(string shown)
        {
            return int.Parse(shown, NumberStyles.AllowLeadingSign, NumberFormatInfo.CurrentInfo);
        }

        // A stock as GeneralControlsController.ResourceReportString shows it. From 1000 up,
        // TIUtilities.FormatBigNumber rounds to 1 decimal of a thousand, a million and so on. Below that it
        // cuts to 1 decimal. With an income of exactly 0 the screen can show more digits below 1.
        //
        // `small` is for Antimatter, where TIUtilities.FormatSmallNumber shows amounts below 1000: the
        // digits of TIUtilities.DecimalPlaces, and below 0.001 whole millionths, billionths and so on.
        public static double Stock(float amount, bool small)
        {
            double value = amount;
            double size = Math.Abs(value);
            if (size >= 1000)
            {
                double unit = UnitOf(size);
                return Math.Round(Math.Round(value / unit, 1, MidpointRounding.AwayFromZero) * unit);
            }
            if (!small) return Math.Truncate(value * 10) / 10;
            return Math.Round(value, PlacesOf(size), MidpointRounding.AwayFromZero);
        }

        // Of TIUtilities.FormatBigNumber: a thousand, a million, a billion or a trillion.
        private static double UnitOf(double size)
        {
            if (size >= 1e12) return 1e12;
            if (size >= 1e9) return 1e9;
            return size >= 1e6 ? 1e6 : 1e3;
        }

        // Of TIUtilities.FormatSmallNumber. 6, 9, 12 or 15 stand for whole millionths, billionths and so on.
        private static int PlacesOf(double size)
        {
            if (size >= 1) return 1;
            if (size > 0.1) return 2;
            if (size > 0.01) return 3;
            if (size >= 0.001) return 4;
            int places = 6;
            while (places < 15 && size > 0 && size < Math.Pow(10, -places)) places += 3;
            return places;
        }

        // A site's lowest and highest output before a survey, as BaseSiteListItemController.SetListItem
        // shows them: both cut to whole units, but the highest to 1 decimal if the lowest is 0. From 1000
        // up, both are rounded to whole thousands. If they are equal it shows one stock.
        public static double[] SiteOutput(float lowest, float highest)
        {
            if (highest <= lowest)
            {
                double only = Stock(lowest, true);
                return new[] { only, only };
            }
            return new[] { CutTo(lowest, 0), CutTo(highest, lowest == 0 ? 1 : 0) };
        }

        private static double CutTo(float amount, int decimals)
        {
            if (Math.Abs(amount) >= 1000) return Math.Round(amount / 1000.0, MidpointRounding.AwayFromZero) * 1000;
            double scale = decimals == 0 ? 1 : 10;
            return Math.Truncate(amount * scale) / scale;
        }

        // Text that the screen lays out with line breaks and tabs. Null stays null.
        public static string OneLine(string text)
        {
            return text == null ? null : string.Join(" ", text.Split((char[])null, StringSplitOptions.RemoveEmptyEntries));
        }

        // The conditions that fail in a text of the relations tooltips. Its first line is the sum of the
        // others. Each ends in `failed`, and some languages begin it with a dash of their own.
        public static List<string> FailedConditions(string feedback, string failed)
        {
            string end = OneLine(JsonText.Clean(failed));
            return feedback.Split('\n').Skip(1).Select(line => OneLine(JsonText.Clean(line)))
                .Where(line => line.EndsWith(end, StringComparison.Ordinal))
                .Select(line => line.Substring(0, line.Length - end.Length).TrimStart('-', '\u2013', ' ').TrimEnd()).ToList();
        }

        // FoundHabOperation.ActorCanPerformOperation. `change` is negative for what the hab uses.
        public static bool HasMissionControlFor(float capacity, float use, float change)
        {
            return Math.Max(0, Math.Round((double)capacity) - use) >= -change;
        }

        // A number as the format "N0" shows it.
        public static double Whole(float value)
        {
            return Math.Round((double)value, MidpointRounding.AwayFromZero);
        }

        // A fraction to the whole percent that the format "P0" shows.
        public static double WholePercent(float fraction)
        {
            return Math.Round((double)fraction, 2, MidpointRounding.AwayFromZero);
        }

        // A chance that Utilities.VariableTruncate has already cut to 2 decimals, without the noise
        // of its single-precision division. The cut itself is left to the game: it multiplies in
        // single precision, which the game's runtime may do in double, and 0.29 then becomes 0.28.
        public static double Hundredths(float cut)
        {
            return Math.Round((double)cut, 2);
        }
    }
}
