# Decisions: every choice in a phase

For planning a phase or "should I do X?"; `strategy` has the direction.

**Show the player only what survives.** [R] = checked in the files of game 1.0.65; the rest is judgement. Real odds: `evaluate_mission`, worked out anew only in the mission phase.

**Every mission binds a councilor until the next phase**, half a month at two phases a month. So its price is that councilor's next best mission. A tenth of failures are critical [R]. In Coup, Increase Unrest, Assassinate, Extract, Steal Project, all Sabotage and taking space assets, that can get your councilor held for a month [R].

## A. The councilor's turn

| Mission (pays with) | Gives | Worth it when | Not now when |
|---|---|---|---|
| Control Nation (Influence) | a free point, for good | it serves the aim, capacity allows | no free point |
| Defend Interests (20 Influence) | +10 against Purge and Crackdown, but +1 per defended point against Coup; 450 days for one point, less each for more; a hab 60 [R] | core; `defended_until` before the next phase | serves no aim |
| Public Campaign (Money) | support | a Control Nation there follows. It resolves first, so two councilors can do both in one phase [R] | nothing planned there |
| Advise (10 Influence EACH phase) | +1% research per Science, +1% investment points per Administration, for the whole nation; also at your own hab [R] | attribute 8+, large nation, mostly yours | Influence is short; one is usually enough |
| Crackdown (Influence) | point disabled 1 month, critical 2; ends its defence; Purge +10 [R] | your Purge follows | nobody can Purge; `defended` |
| Purge (Influence) | takes a rival's point | 60%+, serves the aim | free points left; `defended` |
| Investigate Alien Activity (5 Operations) | research bonus, 2 XP, never fails [R] | a site is open | a core defence runs out |
| **Contact** (10 Influence) | opens a trade (`trade_value`) or treaty; needs a known councilor of theirs [R] | to swap a surplus or lower anger: any deal by about 9, a generous one 18 [R] | nothing to offer. Their offer needs no turn |

**Watch and guard**
- **Surveil Location** (free): for one phase, +12 to notice agents who act in the region or next to it. With Investigation 10, an agent with Espionage 6 is noticed 93% instead of 17% [R]. Worth it where you were just attacked, or before Detain. It can also show a hidden alien site. Most sightings fade within a phase [R]: **follow up at once.**
- **Investigate Councilor** (Operations). Rival: opens details, mission, secrets; +1, +3, +5 to Detain, Assassinate, Turn [R]. Own: one success shows the true Loyalty [R].
- **Protect Target** (free): adds the guard's Security or Command [R]; for a target seen in danger. **Go To Ground** (free): rivals lose most of what they know of them [R]; after a sighting.

**Against councilors**
- **Detain** (Operations), defence 8 + Security. Investigation 10, 8 Operations, mission known, against Security 5: 82%. It stops what the target does this phase if that comes later in the order (Crackdown, Coup, Purge), and holds them half a month, critical one month, without orgs or income [R]. Low anger (2; Assassinate 10) [R]. **Worth it** against an agent seen working on your core.
- **Assassinate** (Operations), defence 12 + Security + their points there. Same case with Espionage 10: 50%, less where they hold points. The seat gets refilled. Read `traits`: Hard Target kills an unguarded agent on a critical failure; Untouchable makes your agent Marked (-10 Security) and Beloved makes an atrocity, unless the success is critical [R]. **Seldom worth a turn alone.**
- **Both in one phase**, two councilors: Detain has the better chance, so it goes first; then Assassinate has +8 and 50% becomes about 93%. In all: kill about 86%, both about three in four. Derived, not seen in play.
- **Turn** (Influence): you see what that faction knows and can make the agent's missions fail; at most two agents. Needs all secrets; defence 15 + Loyalty + V, which is twice the distance of views, at least 2 [R]. At 16 Influence, 50% needs Persuasion = Loyalty + V + 5.

**Loyalty: Inspire** (Influence, on another councilor)
- Success adds 1 or 2, critical 2 or 3; a failure can cost 1, a critical failure 2 or 3 [R]. Persuasion 10 and 8 Influence: 89%. From 8 to 12 takes about three turns. It lasts. It comes before a Turn in the same phase [R].
- A strong rival (Persuasion 15, secrets known, 16 Influence) whose views are nearest turns Loyalty 8 at 50%, 12 at 18%, 16 at 7%; others less.
- **Worth it** if true Loyalty is under about 8 and the councilor is developed or a target. At 15+ only when idle. The shown value can mislead: investigate first.
- It can win back a turned councilor, the likelier the higher the Loyalty [R]; else dismiss.
- Demanding loses 1 for each critical failure in your faction, Ethical 1 per atrocity [R]. Neither can be removed.

**Against nations**
- **Increase Unrest** (Operations): +0.5, half that above twice `unrest_rest_value` (`get_nation`); it drifts back 0.25 a month [R]. Above 2, each half point costs all owners 5% of investment points [R]. **Seldom worth it**: a revolution needs about 10, most of a year from a rest value of 5, years from 3. Exceptions: before a Coup (+1 per point [R]); or the capital region of a lost nation, which can break away earlier [R].
- **Coup** (Operations): removes all other factions there; you keep yours and gain 1, critical 2 [R]. Defence 8 + cohesion + democracy + economy + more [R]. The nation can lose up to 10% GDP and leaves its federation [R]. For 50%+ where one rival holds most; angers every owner.
- **Stabilize** (Operations): -0.5, half below half the rest value; it drifts back too [R]. For a peak. For good: Unity priority, each point of cohesion lowers the rest value by 1 [R].
- **Set National Policy** (10 Influence, executive): war, allies, federation, merging. For a named goal.

**Only for a named need:** Hostile Takeover (Money; 10 + their Administration and more) for an org; Steal Project; Sabotage Project (at most half or 5,000, once each [R]); other Sabotage, assaults.

**Idle councilor:** a cheap contested mission gives XP even at 30% if failure costs nothing (2 or 1, against 1 for Advise or Surveil) [R]. **Missions set to repeat** go on, and go on costing [R]: review them each phase.

**A mission nobody can do:** look for an org (`missions`) or trait before you recruit.

## B. XP: spend or hold

2 XP for a contested success or Investigate Alien Activity, 3 for Assassinate, else 1 [R]: 2 to 4 a month. **`augmentations` (an `include` of `get_councilors`) has live prices: it decides.** An upgrade costs double if the profession has no natural chance for it [R].

| Buy | XP | Against attribute points (20 each, any level [R]) |
|---|---|---|
| **Eminent** | 20 | +6 Influence a month, easier to notice: beats a point |
| **Opinion Leader** | 20 | +4 Influence; +2 Persuasion where democracy is 6+; easier to notice: beats a point |
| Connected, then Puppet Master | 20, 40* | +3 Influence, then +5 and the mission Control Nation: if that is missing |
| Affluent, Prosperous, Wealthy | 10, 20*, 40* | +3, +2, +5 Money a month: early |
| Hard Target | 20 | +2 Security: beats a point for a target |
| National Hero | 30 + 50 Influence | +3 Persuasion, -1 Security at home, and Inspire: if free points remain at home, or nobody can Inspire |
| Media Darling, then **Elder Statesman** | 40*, 60* | each +1 Persuasion there, +3 Influence: even at best; worse when doubled |
| Famous, then Megastar | 40*, 60* | +3 Influence each; Megastar gives Public Campaign, bars Go To Ground, easy to notice: worse |
| Senior scientist | 40 | +1 Science, +5 research, +10% in the field: about two points |

*or double. Values [R]. **First steps are the bargains.** 40 XP takes about a year; unspent, it dies with the councilor. Above capacity, a point of Persuasion, Command or Administration also saves Influence.
- **Early on, spend. Hold only** for a named item that beats the points it replaces and that this councilor will use for years.
- Traits of a group exclude each other: Eminent, Opinion Leader, Connected; Government, National Hero [R].

**Bad traits** cost XP too, never doubled [R]. Remove what hurts this role now:
- Earthbound (20) before a space task. Cautious, Enemy of the State, Non Grata (20; the last two also Influence) when a needed nation is barred.
- Addict (40): returns 2 Security and 1 Money a month. Indulgent (20): 2 Money; -4 Loyalty at zero.
- Insecure, Anxious, Loss Averse (20): 1 Loyalty per event (Loss Averse: per hab tier); later.
- Corrupt (40): -3 Loyalty, -4 Money, but +3 Influence, +2 Espionage: remove if rivals may turn them. Paranoid: keep in a spy.

## C. No turn needed

- **Direct investment**: buys priority points at once; price in `direct_investment` (`get_nation`), where you hold a point. One mission control: over 3,000 Money and, by nation, 150 to 850 Influence. A Boost step (at most 0.4 a year): over 1,500 Money. Funding: about 40 Influence in a nation all yours, 75 to 100 elsewhere, for 13 to 16 Money a YEAR. Federations share Boost, Funding: see `nation_value`. **Seldom worth it**, unless only mission control blocks a site.
- **Orgs**: buy if `can_take` names someone and it fits the role. Selling returns a third of the Money, moving costs a fifth [R].
- **Recruit** (30, 60, 120 Influence): empty seat first. **Dismiss**: XP is lost [R].
- **Check:** priorities, techs and projects (no empty slot), launches and habs (`strategy`), armies and ships for a named task. Switching off an own point for 6 months frees capacity; no income, easier to Purge [R].
