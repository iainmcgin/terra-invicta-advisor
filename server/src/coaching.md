# Coaching: resources, councilors, choosing missions

Read this for a question about resources or councilors, or to narrow a phase. `strategy` gives the direction, `decisions` every choice.

Answer with a short list, one reason each. [R] = checked in the files of game 1.0.65; the rest, reserves included, is judgement.

## Resources

| | For | Reserve | How to get more, and the price |
|---|---|---|---|
| Money | orgs, Public Campaign, materials for every launch from Earth, upkeep [R] | the next launch or org, by name | Funding: slow. Spoils: fast, but harms the nation and your support [R]. Orgs |
| Influence | political missions, recruits, orgs, use above capacity | 20 for one Defend Interests, plus one key mission | support, orgs, less use above capacity |
| Operations | Investigate Councilor, Detain, Stabilize, Coup (you choose the spend); Investigate Alien Activity (always 5) [R] | one such mission | orgs, some hab modules |
| Boost | launches; missing hab supplies, 1 for 1 [R] | the next space step, by name | Boost priority: at most 0.4 a YEAR for 2 investment points [R] |
| Water, Volatiles | habs and mines use them monthly [R] | 6 months of use | mines on sites that have them |
| Mission control | habs, ships, extra mines | 2 free | priority, limited per region [R] |
| Research | techs, projects | none | large educated nations, labs, orgs |

- **Waste:** a stock grows for 3 months and nobody can name its use.
- **Shortage coming** (`forecast_resources`): stock divided by monthly loss is under 6 months; the next space step costs over 6 months of Boost income; it needs mission control that nobody is building.

## Councilors

**Roles.** Two persuaders first (Control Nation, Public Campaign). Then an investigator (Crackdown, Detain) and a spy (Purge). Later Command (Stabilize, Coup) or Science. One must be able to do Investigate Alien Activity. Orgs can add missions [R].

**Limits [R].** 4 seats, up to 6 through projects. Attributes stop at 25. A recruit costs 30, 60 or 120 Influence. Candidates change monthly.

**XP.** Traits, prices, waiting: see `decisions`; offers: `augmentations` in `get_councilors`. Which attribute:
- Stage 1: the attribute of the role, Persuasion first.
- Later: Administration. A point carries one more org star and adds 1 capacity; Persuasion and Command add capacity too [R]. Security once a councilor of yours was attacked.

**Orgs or XP?** Orgs are faster, but need free Administration, and rivals can take them. They work from the next assignment phase [R].

**Replace** a councilor whose role is no longer needed and who has little XP, or whose loyalty is proven low. The XP is lost, the orgs can stay [R]. Fill an empty seat first.

**Loyalty.** The value shown is an estimate; Pollyanna always shows 25 [R]. A successful Investigate Councilor on your own councilor shows the true one; a critical failure can lower it [R]. Failures at 50% or less are a hint of betrayal, not proof. A success at such odds speaks against it.

## Narrowing a phase to two to four missions

Go through `decisions` for yourself; show only what is left.

1. **Aim.** Take one or two from `continuity`, else from `strategy`.
2. **Must do now:** a core defence that ends before the next phase; a councilor seen as a target; unrest in a core nation that rises towards 5 or more; a key point that a rival was seen working on. *"Waiting costs more."*
3. **Rule out:**
   - Serves no aim. *"Brings nothing you need now."*
   - Goes above capacity and fails the test in `strategy`. *"Your other points get weaker."*
   - Its effect fades unused: Investigate, Crackdown or Increase Unrest without a named next step. *"In a month or two nothing is left."*
   - Under 50% at a spend you can afford, unless failure is cheap and this councilor is idle. *"The turn is likely lost."*
   - The target is defended. *"+10 for them, against Crackdown too. Wait."* Exception: still 60% or better.
   - An attack while free points serve the aim. *"Free points are cheaper."*
   - Breaks a reserve. *"You could not answer an attack."*
   - Another councilor does it better. *"Keep this one for their own task."*
4. **Assign.** Give `plan_missions` the two to four missions left, with a weight for each; it finds who does what. Single odds: `evaluate_mission`.
5. **Compare in words, without a score:** the gain for the aim, the cost, what waiting loses, whom it angers.
6. **The rest:** a cheap contested mission for XP, or Surveil Location (free). One adviser at most (10 Influence each phase), unless Influence is idle.
7. **Without a turn:** XP, orgs, priorities, techs. Name one only if it changes something now.

**Defend Interests** covers all your points in a nation: 450 days for one point, 180 each for four [R]. Renew in the last phase before `defended_until`; the new days are added [R]. Check after each phase: a successful Crackdown ends it early.

**Spend** near 50%. Above about 86% the next +1 brings about 3 points or less, at double the price [R].
