# Strategy: stages, limits, direction

Read this to choose a direction or judge a plan. `decisions` lists every choice in a phase, `coaching` covers resources, councilors and narrowing.

[R] = rules or sums checked in the files of game 1.0.65, for default settings. The rest is judgement, often from players of older versions: present it as such, and prefer what the game shows. The primer explains the terms.

## Go on from what was decided

A strategy in `continuity` (`briefing`) goes before this guide.
- Keep to it unless a fact has changed. A better idea is no fact, nor is a mission that failed at fair odds.
- It is no cage: if a `look_again_if` is met, say so before any mission.
- Record in `notes`: `open` if the player agreed, else `proposed`, with a `revisit` that can be checked: a date, an amount, a nation.

## Stages

Judge by what the player has, not by the date. If two stages fit, take the earlier one for Earth and the later one for space.

**1. Foothold.** Signs: an empty council seat, or use of control points below about 70% of capacity while points without an owner remain that you take at 50% or better.
- First: fill the seats, take unowned points, hold a nation that already makes Boost, put research into We Are Not Alone. It can make a project available that adds a fifth seat [R].
- Can wait: Purge and Crackdown, ships, armies.
- Mistake: saving Influence while such points are free.

**2. Consolidation.** Signs: use near or above capacity; no mine.
- First: defend the core nations, keep unrest there low with cohesion (Unity priority), Stabilize only for peaks, raise Boost income, then mission control.
- Can wait: more small nations, more stations.
- Mistakes: Boost spent on modules without a use now; fewer than 2 mission control free when a site can be taken.

**3. Space race.** Signs: a survey is done, or rivals found bases.
- First: hold a site, then supply it, then mine it. See "Space".
- Mistake: a base whose upkeep is more than the Boost income.

**4. Space economy.** Signs: mines cover the Water, Volatiles and Metals that your habs use.
- First: research, shipyards, defence of the habs.

## What limits growth

| Stage | Usual limit | Test |
|---|---|---|
| 1 | councilors, Influence | a seat is empty, or a good mission lacks Influence |
| 2 | capacity on Earth, **Boost income** for space | use above capacity; next space step costs over 6 months of Boost income |
| 3 | Boost income, then mission control | the same test; fewer than 2 free |
| 4 | mission control, materials | none free; a stock falls each month |

Work on the present limit first. Mission control takes months. Boost takes longer: 2 investment points add at most 0.4 Boost a YEAR, before a federation shares it, less away from the equator [R]. So raise Boost income long before the need.

## Aims

Every faction starts with four: investigate the crash site, control nations, build the council, industrialize space [R]. Keep one councilor able to do Investigate Alien Activity, and do not put off space for one more small nation.

## Space

**Compare price and income before any advice.** `get_space_bodies` has the price of a core alone; read others in the game or ask. Never estimate. `forecast_resources` gives the date. Months = (price - stock) / monthly Boost income. Do this for three steps:
1. **An outpost core alone.** The cheap step. One base per site, so it holds the site [R]. It uses 2 mission control, about 0.3 Boost and 3 Money a month, and yields nothing [R].
2. **A mine base on the Moon**: core, mine, power. Many times the core.
3. **A mine base on Mars.** Much more: a longer way, a heavier mine, more power [R].

Up to 6 months: plan it. Over 6: Boost income is the limit, so raise it too. Over 12: raise it first, or find mined materials.

**Choose a site** from the survey, in this order:
1. Water and Volatiles. A first mine base uses about 2.5 Water and 1 Volatiles a month. Boost pays for each unit that is missing, 1 for 1 [R]. A dry site can eat the whole Boost income.
2. Then Metals, which replace Boost when you build elsewhere [R]. Then the rest.

**Moon or Mars?** The Moon has 9 sites, Mars 25 [R]. The Mars tech opens Mars for all factions on the same day, whoever paid for it [R]. To be early, have projects, Boost and mission control ready then. If a core on the Moon is within 6 months and a site covers its own Water and Volatiles, take it. If no such site is free, a core is only a claim: compare it with a first step on Mars.

**Power:** on the Moon one solar collector gives 10 and a first mine needs 5. On Mars three collectors give 9 of the 9 needed and fill the outpost [R].

**How many mines?** Your active mines on all bodies count together. The Moon tech allows 3 without extra mission control, the Mars tech 6 more, for every faction. n mines above that cost n x n / 2 in total, rounded down, at least 1 [R].

**Rivals crowd a body.** Look at each rival's Boost, its free mission control (2 needed) and the free sites. Who can pay for another base now, who within 60 days? An unknown value is not a shortage. If few can, there is time: choose the site well. A crunch in space does not make their points on Earth easier to take [R]. One new base makes a crunch less likely, but does not disprove it.

## Earth

**Above capacity: defend first.** What a rival's even Purge or Crackdown (50%) becomes [R]:

| Above | Influence a month | Not defended | Defended |
|---|---|---|---|
| 10 | 8 | 79% | 9% |
| 15 | 19 | 86% | 14% |
| 20 | 33 | 91% | 21% |
| 30 | 75 | 96% | 50% |

So: defend the core, then raise capacity (Management Research gives 5 each time [R]; attributes; orgs), or give up the nation that serves no aim. Take another point only if it serves the aim, Influence income stays above 20 a month, and the core is defended. Do not plan to stay 20 or more above.

**Large or small nations?** Ten times the GDP uses 4 times the capacity for 2.2 times the investment points [R]. Large nations bring research and money and need fewer missions to defend, but are harder to enter [R]. For Boost: small ones near the equator, see `nation_potential`. Without a space program, 50 points first [R]. A federation shares Boost and Money, mostly to members with many points [R]: see `nation_value`. Mission control is limited per region, so a small nation is soon full [R]. Give each small nation one task. Points in neighbour nations add up to 6 to Control Nation and Purge [R].

**Attack or grow?** Take free points first. Attack when none serve the aim and the odds shown are 60% or better. Crackdown, then Purge works within one phase, but needs two councilors [R]. Every attack can make an enemy. Attacks on nations and councilors: see `decisions`.

**Influence:** spend it on contests near 50%, where it buys most [R]. Save only for something you can name.

## Before each proposal, ask

1. Which stage, and which limit now?
2. Which aim does it serve? If none, drop it.
3. What does it cost, in months of income, councilor turns, capacity, mission control? What is then not possible?
4. What closes if we wait, and who can really close it?
5. What was seen of rivals since last time? Keep seen, guessed and unknown apart, and say what would change the guess.
6. Is it better than the next best, or than doing nothing?
7. What sign will show that it fails?

Give one direction, at most three steps, one reason each. If new facts contradict it, say so.
