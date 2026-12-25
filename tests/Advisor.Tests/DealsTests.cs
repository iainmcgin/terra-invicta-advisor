using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class DealsTests
{
    private static readonly DateTime Noon = new(2027, 3, 1, 12, 0, 0);

    private static Deal Full() => new()
    {
        Faction = new Ref { Id = 4, Name = "Humanity First" },
        Give = { new DealItem { Kind = "resource", Name = "Influence", Amount = 5 }, new DealItem { Kind = "hab", Name = "Alpha", Id = 7 } },
        Get = { new DealItem { Kind = "org", Name = "Org", Id = 9 } },
        Treaty = "NAP", ExchangeIntel = true, ImprovesRelations = true,
    };

    private static DealItem Org(int id) => new() { Kind = "org", Name = "Org " + id, Id = id };

    private static DealItem Money(double amount) => new() { Kind = "resource", Name = "Money", Amount = amount };

    private static Deal Table(DealItem[]? give = null, DealItem[]? get = null) => new()
    {
        Faction = new Ref { Id = 4, Name = "Humanity First" }, Give = [.. give ?? []], Get = [.. get ?? []],
    };

    // Give 5 of 8: the window then has 3 in that row, and has taken off the org that is no longer the player's.
    [Fact]
    public void Trade_that_changed_its_own_table_is_told_as_it_was_made()
    {
        var made = Deals.Judge(new TradeEnd
        {
            Seen = Table([Money(5), Org(1)], [Org(2)]),
            Table = Table([Money(3)]),
            Paid = { ["Money"] = 5 },
            Given = { Org(1) },
            Received = { Org(2) },
        });
        Assert.True(made.Completed);
        Assert.Equal([("Money", 5), ("Org 1", null)], made.Deal.Give.Select(i => (i.Name, i.Amount)));
        Assert.Equal(["Org 2"], made.Deal.Get.Select(i => i.Name));
    }

    [Fact]
    public void Item_taken_off_the_table_before_the_trade_is_not_in_it()
    {
        var made = Deals.Judge(new TradeEnd { Seen = Table([Money(5), Org(1)]), Table = Table([Money(9)]), Paid = { ["Money"] = 9 } });
        Assert.Equal([("Money", 9)], made.Deal.Give.Select(i => (i.Name, i.Amount)));
    }

    [Fact]
    public void Item_that_moved_and_is_still_on_the_table_is_told_once()
    {
        var made = Deals.Judge(new TradeEnd { Seen = Table([Org(1)]), Table = Table([Org(1)]), Given = { Org(1) } });
        Assert.True(made.Completed);
        Assert.Single(made.Deal.Give);
    }

    // The game shows better relations for a gift, and an org taken off can make a trade look like one.
    [Fact]
    public void Better_relations_are_as_seen_before_the_trade()
    {
        var after = Table([Money(3)]);
        after.ImprovesRelations = true;
        Assert.False(Deals.Judge(new TradeEnd { Seen = Table([Money(5)], [Org(2)]), Table = after, Paid = { ["Money"] = 5 } }).Deal.ImprovesRelations);
    }

    [Fact]
    public void Org_that_moves_after_a_cancelled_trade_does_not_make_it_a_trade()
    {
        var table = Table([Org(1)]);
        Assert.Null(Deals.Judge(new TradeEnd { Seen = table, Table = table, Given = { Org(1) }, Price = 10, GainsAfter = { 10 } }));
        // The refund of another faction's offer is theirs and cannot be seen, but the ledger can.
        var paid = Table([Org(1), Money(5)]);
        Assert.Null(Deals.Judge(new TradeEnd { Seen = paid, Table = paid, Given = { Org(1) } }));
    }

    // Another mission of the player is aborted at the same moment.
    [Fact]
    public void Refund_of_another_mission_does_not_cancel_a_trade()
    {
        var org = Table([Org(1)]);
        Assert.True(Deals.Judge(new TradeEnd { Seen = org, Table = org, Given = { Org(1) }, Price = 10, GainsAfter = { 7 } }).Completed);
        // It was there before the window closed.
        Assert.True(Deals.Judge(new TradeEnd { Seen = org, Table = org, Given = { Org(1) }, Price = 10, GainsBefore = { 10 }, GainsAfter = { 10 } }).Completed);
        // Another faction's offer: its price is not the player's.
        Assert.True(Deals.Judge(new TradeEnd { Seen = org, Table = org, Given = { Org(1) }, GainsAfter = { 10 } }).Completed);
    }

    [Fact]
    public void Treaty_that_is_new_was_made_even_if_the_same_price_came_back()
    {
        var treaty = new Deal { Faction = new Ref(), Treaty = "NAP" };
        Assert.True(Deals.Judge(new TradeEnd { Seen = treaty, Table = treaty, TreatyMade = true, Price = 10, GainsAfter = { 10 } }).Completed);
    }

    [Fact]
    public void Trade_in_the_ledger_was_made_even_if_a_refund_is_there_too()
    {
        var table = Table([Money(5)]);
        Assert.True(Deals.Judge(new TradeEnd { Seen = table, Table = table, Paid = { ["Money"] = 5 }, Price = 10, GainsAfter = { 10 } }).Completed);
    }

    [Fact]
    public void Trade_with_no_part_that_changed_hands_was_cancelled()
    {
        foreach (var table in new[] { Table([Org(1)]), Table(get: [Org(1)]), Table(get: [new DealItem { Kind = "project", Name = "P" }]) })
            Assert.Null(Deals.Judge(new TradeEnd { Seen = table, Table = table }));
        var treaty = new Deal { Faction = new Ref(), Treaty = "NAP" };
        Assert.Null(Deals.Judge(new TradeEnd { Seen = treaty, Table = treaty, TreatyMade = false }));
        Assert.True(Deals.Judge(new TradeEnd { Seen = treaty, Table = treaty, TreatyMade = true }).Completed);
    }

    [Fact]
    public void Trade_that_leaves_no_mark_is_not_known()
    {
        var given = Table([new DealItem { Kind = "project", Name = "P" }]);
        Assert.Null(Deals.Judge(new TradeEnd { Seen = given, Table = given }).Completed);
        Assert.Null(Deals.Judge(new TradeEnd { Seen = given, Table = given, Price = 10, GainsAfter = { 10 } }));
        Assert.Null(Deals.Judge(new TradeEnd { Seen = Table([Money(5)]), Unreadable = true }).Completed);
        // An org that was seen and then taken off says nothing about the rest.
        Assert.Null(Deals.Judge(new TradeEnd { Seen = Table([Org(1)]), Table = given }).Completed);
    }

    // With another window in its place there is no table left.
    [Fact]
    public void Trade_whose_window_was_replaced_is_told_from_what_was_seen()
    {
        var made = Deals.Judge(new TradeEnd { Seen = Table([Money(5), Org(1)]), Paid = { ["Money"] = 6 }, Given = { Org(1) } });
        Assert.Equal([("Money", 6), ("Org 1", null)], made.Deal.Give.Select(i => (i.Name, i.Amount)));
        Assert.Null(Deals.Judge(new TradeEnd { Seen = Table([Money(5)]), Price = 10, GainsAfter = { 10 } }));
    }

    [Fact]
    public void Line_names_all_parts_of_a_trade() => Assert.Equal(
        "Trade with Humanity First. You gave: 5 Influence, Alpha (hab). You got: Org (org). Treaty: non-aggression pact. Intel exchanged once. Better relations.",
        Deals.Text(Full(), true));

    [Fact]
    public void Line_does_not_claim_a_trade_whose_result_is_not_known()
    {
        var text = Deals.Text(Full(), null);
        Assert.StartsWith("Trade offered to or by Humanity First, result not known. You give: 5 Influence", text);
        Assert.DoesNotContain("gave", text);
        Assert.DoesNotContain("got", text);
    }

    [Fact]
    public void Table_with_nothing_on_it_is_no_trade() => Assert.Null(Deals.Judge(new TradeEnd { Seen = Table(), Table = Table() }));

    [Theory]
    [InlineData("Trade Debit", false, "trade")]
    [InlineData("Purge", true, "mission")]
    [InlineData("Narrative Event", false, "event_choice")]
    [InlineData("PavonisInteractive.TerraInvicta.LaunchProbeOperation", false, "operation")]
    [InlineData("PavonisInteractive.TerraInvicta.BombardOperation_High", false, "operation")]
    [InlineData("Effect.GainExoticsFromSpaceIndustry", false, "effect")]
    // Names the faction that took it, which the player may not know.
    [InlineData("Transfer to ResistCouncil", false, "other")]
    [InlineData("Transfer from ResistCouncil", false, "other")]
    [InlineData("-1234567", false, "other")]
    [InlineData(null, false, "other")]
    public void Reason_never_repeats_the_label(string? label, bool isMission, string reason) =>
        Assert.Equal(reason, PaymentList.ReasonOf(label!, isMission));

    // The server knows the reasons from the schema only.
    [Fact]
    public void Every_reason_is_in_the_contract()
    {
        var schema = File.ReadAllText(Path.Combine(Repository.Root, "contract", "log.schema.json"));
        var line = schema.Split('\n').Single(l => l.Contains("\"reason\": {"));
        // Whole words: `ship` is also a part of `ship_cancelled`.
        var words = System.Text.RegularExpressions.Regex.Matches(line, @"\w+").Select(m => m.Value).ToHashSet();
        Assert.All(PaymentList.Reasons.Values.Concat(["mission", "operation", "effect", "other"]), r => Assert.Contains(r, words));
    }

    // DocumentRepair takes broken items out of a document's lists, on the writer's thread.
    [Fact]
    public void Repairing_a_copy_of_a_deal_leaves_the_deal_whole()
    {
        var deal = Full();
        deal.Give[1].Name = null!;
        var doc = new ScreenDoc { Session = "s", GameDate = "2027-03-01", Trade = new Trade { Deal = deal.Copy() } };

        JsonText.Write(doc, doc.Errors);

        Assert.Single(doc.Trade.Deal.Give);
        Assert.Equal(2, deal.Give.Count);
        Assert.Equal(Deals.Text(Full(), true), Deals.Text(Full().Copy(), true));
    }

    [Fact]
    public void Newest_payments_come_first_and_equal_times_keep_their_order()
    {
        var list = new PaymentList();
        list.Add(Noon, "ship", "Metals", -3);
        list.Add(Noon, "ship", "Water", -2);
        list.Add(Noon.AddDays(-1), "ship", "Boost", -1);
        list.Add(Noon.AddDays(1), "trade", "Money", 4);
        list.Add(Noon, "trade", "Money", 5);
        Assert.Equal([("2027-03-02", 4), ("2027-03-01", -3), ("2027-03-01", -2), ("2027-03-01", 5), ("2027-02-28", -1)],
            list.ToList().Select(p => (p.Date, p.Amount)));
    }

    [Fact]
    public void Only_the_newest_payments_are_kept_and_the_rest_need_not_be_read()
    {
        var list = new PaymentList();
        for (var i = 0; i < PaymentList.Limit; i++) Assert.True(list.Add(Noon.AddHours(-i), "ship", "Metals", i));
        Assert.False(list.Add(Noon.AddYears(-1), "ship", "Metals", -1));
        Assert.True(list.Add(Noon.AddMinutes(1), "trade", "Money", 7));
        var kept = list.ToList();
        Assert.Equal((PaymentList.Limit, 7, PaymentList.Limit - 2), (kept.Count, kept[0].Amount, kept[^1].Amount));
    }

    [Fact]
    public void Amount_that_is_no_number_is_left_out()
    {
        var list = new PaymentList();
        Assert.True(list.Add(Noon, "ship", "Metals", double.NaN));
        Assert.Empty(list.ToList());
    }
}
