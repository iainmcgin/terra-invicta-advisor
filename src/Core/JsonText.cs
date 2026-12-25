using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text.RegularExpressions;
using Newtonsoft.Json;
using Newtonsoft.Json.Serialization;

namespace TerraInvictaAdvisor.Core
{
    public static class JsonText
    {
        // Shared because it caches what it learns about the model's types. It is thread-safe.
        private static readonly IContractResolver Resolver = new DefaultContractResolver();

        private static readonly Regex LineBreakTag = new Regex(@"<br\s*/?>", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

        // TextMesh Pro's tags by name, and its short form for a color, <#fff>. Anything else in
        // angle brackets is text: players can name things.
        private static readonly Regex Tag = new Regex(
            @"<(#[0-9a-f]{3,8}|/?(align|allcaps|alpha|b|color|cspace|font|font-weight|gradient|i|indent|line-height"
            + @"|line-indent|link|lowercase|margin|margin-left|margin-right|mark|material|mspace|nobr|noparse|page|pos"
            + @"|quad|rotate|s|size|smallcaps|space|sprite|style|sub|sup|u|uppercase|voffset|width)(=[^<>]*|\s+[a-z]+=[^<>]*)?\s*/?)>",
            RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

        // Changes `doc`: whatever the contract cannot hold is taken out first and reported in
        // `errors`. If that is the document's own list, the reports are in the text returned.
        // Throws when a part of the document itself is missing, as nothing valid can be written.
        // One overload for each document, because the repair would change any object it is given.
        public static string Write(SnapshotDoc doc, List<string> errors)
        {
            return WriteDocument(doc, errors);
        }

        public static string Write(OddsDoc doc, List<string> errors)
        {
            return WriteDocument(doc, errors);
        }

        public static string Write(ScreenDoc doc, List<string> errors)
        {
            return WriteDocument(doc, errors);
        }

        public static string Write(LogDoc doc, List<string> errors)
        {
            return WriteDocument(doc, errors);
        }

        private static string WriteDocument(object doc, List<string> errors)
        {
            if (doc == null) throw new ArgumentNullException("doc");
            new DocumentRepair(errors).Repair(doc);

            // Not JsonConvert or CreateDefault: they apply JsonConvert.DefaultSettings, which the
            // game or another mod may set.
            JsonSerializer serializer = JsonSerializer.Create(new JsonSerializerSettings
            {
                ContractResolver = Resolver,
                Culture = CultureInfo.InvariantCulture,
                Formatting = Formatting.None,
                NullValueHandling = NullValueHandling.Include,
                DefaultValueHandling = DefaultValueHandling.Include,
            });
            using (var text = new StringWriter(CultureInfo.InvariantCulture))
            {
                serializer.Serialize(text, doc);
                return text.ToString();
            }
        }

        // The text without rich text tags, as the player reads it.
        public static string Clean(string s)
        {
            if (s == null) return null;
            return Tag.Replace(LineBreakTag.Replace(s, " "), "").Trim();
        }
    }
}
