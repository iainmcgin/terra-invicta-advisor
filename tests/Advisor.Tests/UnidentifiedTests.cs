using TerraInvictaAdvisor.Core;

namespace TerraInvictaAdvisor.Tests;

public class UnidentifiedTests
{
    private sealed record Person(int RealId, bool Known, bool Broken = false);

    private readonly List<Person> asked = [];

    private TemporaryRefs<object> Refs() => new(o =>
    {
        var person = (Person)o;
        asked.Add(person);
        if (person.Broken) throw new InvalidOperationException("no intel");
        return person.Known ? new Ref { Id = person.RealId, Name = "Name " + person.RealId } : null;
    }, _ => null);

    private static object[] Strangers(int count) => Enumerable.Range(1, count).Select(i => (object)new Person(7000 + i, false)).ToArray();

    [Fact]
    public void Real_id_is_used_only_for_an_identified_target()
    {
        var refs = Refs();
        Assert.Equal(7001, refs.For(new Person(7001, Known: true)).Id);

        var stranger = refs.For(new Person(7002, Known: false));
        Assert.Equal((-1001, "Unknown"), (stranger.Id, stranger.Name));
    }

    [Fact]
    public void Failed_identity_check_counts_as_unidentified()
    {
        var refs = Refs();
        var broken = refs.For(new Person(7001, Known: true, Broken: true));
        Assert.Equal((-1001, "Unknown"), (broken.Id, broken.Name));

        var nameless = new TemporaryRefs<object>(_ => new Ref { Id = 7001 }, _ => null).For(new object());
        Assert.Equal((-1001, "Unknown"), (nameless.Id, nameless.Name));
    }

    private static string NameAt(string? place) => new TemporaryRefs<object>(_ => null, _ => place).For(new object()).Name;

    [Fact]
    public void Unidentified_target_is_named_after_its_visible_place()
    {
        Assert.Equal("Unknown (Seoul, South Korea)", NameAt("Seoul, South Korea"));
        Assert.Equal("Unknown", NameAt(null));
        Assert.Equal("Unknown", NameAt(""));
    }

    [Fact]
    public void Unreadable_place_leaves_the_target_without_one()
    {
        var refs = new TemporaryRefs<object>(_ => null, _ => throw new InvalidOperationException("no view"));
        var stranger = refs.For(new object());
        Assert.Equal((-1001, "Unknown"), (stranger.Id, stranger.Name));
    }

    [Fact]
    public void Place_of_an_identified_target_is_not_asked_for()
    {
        var refs = new TemporaryRefs<object>(_ => new Ref { Id = 7001, Name = "Ann" }, _ => throw new InvalidOperationException("asked"));
        Assert.Equal("Ann", refs.For(new object()).Name);
    }

    // Two rows for one councilor must not give two places.
    [Fact]
    public void Place_is_decided_once_per_sweep()
    {
        var place = "Chad";
        var refs = new TemporaryRefs<object>(_ => null, _ => place);
        var stranger = new object();
        Assert.Equal("Unknown (Chad)", refs.For(stranger).Name);
        place = "Peru";
        Assert.Equal((-1001, "Unknown (Chad)"), (refs.For(stranger).Id, refs.For(stranger).Name));
    }

    // Rows are grouped by the number, and the player's intel can change while a sweep runs.
    [Fact]
    public void Identity_is_decided_once_per_sweep()
    {
        var known = false;
        var refs = new TemporaryRefs<object>(_ => known ? new Ref { Id = 7001, Name = "Ann" } : null, _ => null);
        object first = new(), second = new();
        Assert.Equal(-1001, refs.For(first).Id);
        known = true;
        Assert.Equal((-1001, "Unknown"), (refs.For(first).Id, refs.For(first).Name));
        Assert.Equal(7001, refs.For(second).Id);
        known = false;
        Assert.Equal((7001, "Ann"), (refs.For(second).Id, refs.For(second).Name));
    }

    // Two people can be equal as values. A sweep must still tell them apart.
    [Fact]
    public void Each_target_has_a_number_of_its_own()
    {
        var refs = Refs();
        Assert.NotEqual(refs.For(new Person(7001, false)).Id, refs.For(new Person(7001, false)).Id);
    }

    [Fact]
    public void Unidentified_targets_go_last_in_the_order_of_their_numbers()
    {
        var refs = Refs();
        var place = "a place";
        object ann = new Person(1, true), bob = new Person(2, true), x = new Person(3, false), y = new Person(4, false), z = new Person(5, false);
        bool IsPerson(object o) => o is Person;

        var some = refs.UnidentifiedLast([x, ann, place, y, bob], IsPerson);
        Assert.Equal([ann, place, bob], some.Take(3));
        Assert.Equal([-1001, -1002], some.Skip(3).Select(o => refs.For(o).Id));

        var all = refs.UnidentifiedLast([z, y, x, ann], IsPerson);
        Assert.Same(ann, all[0]);
        Assert.Equal([-1001, -1002, -1003], all.Skip(1).Select(o => refs.For(o).Id));
        Assert.Equal(some.Skip(3), all.Skip(1).Take(2));
        Assert.Equal(5, asked.Count);
    }

    // The chance that 20 targets stay in order by accident is 1 in 20!, about 1 in 10^18.
    [Fact]
    public void Numbers_do_not_follow_the_games_order_and_differ_between_sweeps()
    {
        var strangers = Strangers(20);
        var first = Refs().UnidentifiedLast(strangers, _ => true);
        var second = Refs().UnidentifiedLast(strangers, _ => true);
        Assert.NotEqual(strangers, first);
        Assert.NotEqual(strangers.Reverse(), first);
        Assert.NotEqual(first, second);
    }

    private static Councilor At(string? location) =>
        new() { Name = "Unknown", Location = location, Unknown = { "name" } };

    private static SnapshotDoc Finish(params Councilor[] strangers)
    {
        var doc = new SnapshotDoc { Councilors = { new Councilor { Id = 7001, Name = "Ann" } } };
        var unidentified = new UnidentifiedCouncilors();
        foreach (var stranger in strangers) unidentified.Add(stranger, []);
        unidentified.WriteTo(doc);
        return doc;
    }

    [Fact]
    public void Unidentified_councilors_are_last_by_location_and_numbered_in_that_order()
    {
        var doc = Finish(At("Peru"), At(null), At("Chad"), At("Mars"));
        Assert.Equal(["Ann", "Chad", "Mars", "Peru", null], doc.Councilors.Select(c => c.Id > 0 ? c.Name : c.Location));
        Assert.Equal([7001, -1, -2, -3, -4], doc.Councilors.Select(c => c.Id));
    }

    [Fact]
    public void Order_within_a_location_does_not_come_from_the_games_list()
    {
        var strangers = Enumerable.Range(0, 20).Select(_ => At("Chad")).ToArray();
        var first = Finish(strangers).Councilors.Skip(1).ToArray();
        var second = Finish(strangers).Councilors.Skip(1).ToArray();
        Assert.NotEqual(strangers, first);
        Assert.NotEqual(first, second);
    }

    // The most councilors that a game can hold is far below 1000.
    [Fact]
    public void Files_use_numbers_from_different_ranges()
    {
        var refs = Refs();
        var odds = Strangers(300).Select(s => refs.For(s).Id).ToHashSet();
        var snapshot = Finish(Enumerable.Range(0, 300).Select(_ => At("Chad")).ToArray()).Councilors.Skip(1).Select(c => c.Id).ToHashSet();
        Assert.Equal(300, odds.Count);
        Assert.Equal(300, snapshot.Count);
        Assert.False(odds.Overlaps(snapshot), "The same number in both files would be taken for the same councilor.");
        Assert.All(odds.Concat(snapshot), id => Assert.True(id < 0, "A temporary number looks like a real ID."));
    }

    // An error written while the list is walked would show between which councilors it stood.
    [Fact]
    public void Errors_about_unidentified_councilors_come_last_and_give_no_number()
    {
        var doc = new SnapshotDoc();
        var unidentified = new UnidentifiedCouncilors();
        for (var i = 0; i < 2; i++)
        {
            var record = At(null);
            var errors = new List<string>();
            new RecordReads(record, errors).Gated<string>("job", () => true, () => throw new InvalidOperationException("secret"));
            unidentified.Add(record, errors);
        }
        doc.Errors.Add("councilor 7001 (Ann): job could not be read (X)");
        Assert.Single(doc.Errors);
        unidentified.WriteTo(doc);
        Assert.Equal(["councilor 7001 (Ann): job could not be read (X)",
            "an unidentified councilor: job could not be read (InvalidOperationException)"], doc.Errors);
    }
}
