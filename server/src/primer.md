# Rules of Terra Invicta for reading this server's answers

From the files of game version 1.0.65. Numbers are defaults; techs, traits, difficulty and campaign settings change some. "Point" means a control point, "you" the player's faction.

## Mission odds
- `chance` from `evaluate_mission` already includes every modifier and the bonus for the `spend` beside it. Do not add them again.
- The game sums the bonuses of the acting side and subtracts those of the defence, giving D. If D >= 0, chance = 1 - 0.5 x 0.775^D. If D < 0, chance = 0.5 x 0.775^(-D). So D = 0 is 50%, +1 is 61%, +5 is 86%, +10 is 96%, -5 is 14%.
- A tenth of the success chance is critical success; a tenth of the failure chance is critical failure.
- Spending 1, 2, 4, 8, 16, 32 or 64 adds +1, +2 ... +7 to D (for Money: 10 to 640). 7 steps is the usual limit. Missions with a fixed cost or none always succeed.
- The attribute that adds to D:
  - Persuasion: Control Nation, Public Campaign, Inspire, Turn Councilor, Control Space Asset.
  - Investigation: Crackdown, Detain Councilor, Investigate Councilor.
  - Espionage: Purge, Assassinate, Sabotage, Steal Project.
  - Command: Coup d'Etat, Increase Unrest, Stabilize Nation, Extract Councilor, both Assault missions.
  - Administration: Hostile Takeover.
- Missions resolve between one assignment phase and the next. The chance is worked out again then, so it can change.
- Order in a phase: (1) Defend Interests, Inspire, Protect Target, Advise, Contact, Surveil Location, Go To Ground; (2) missions against councilors, orgs and projects; (3) Crackdown, Coup, Public Campaign, Increase Unrest, Stabilize Nation; (4) Set National Policy; (5) Purge and Control Nation. Within each of 2 to 5, the higher chance goes first across all factions.
- A councilor who secretly works for another faction always fails at a chance of 50% or less (that faction can change the threshold). They always fail to assassinate that faction's councilors.

## Nations
- `unrest`, `cohesion`, `democracy`: 0 to 10. `inequality`: 1 to 9, lower is better. `education`: 1 or more, can pass 10. `sustainability`: higher means less greenhouse gas.
- Investment points (IP) pay for priorities. `get_nation` shows them, and the weights of each control point. Per month: (GDP in billions)^0.35, cut by 10% per unrest level above 2, minus upkeep for armies and navies, less if regions are occupied.
- Research grows with population, GDP per person, education and democracy. Cohesion of 5 is best for it; 0 or 10 is worst. Unrest lowers it, to nothing at 10.
- Unrest drifts to a level that is lower when cohesion and GDP per person are high. Inequality lowers cohesion.
- `military_tech` makes armies and regional defence stronger. It has a maximum, which some global techs raise.
- `public_opinion`: supporters help your Purge, Control Nation, Crackdown, Coup, Increase Unrest and Stabilize Nation there, and give you Influence even where you hold no points.
- Public Campaign: a success has a strength S of 10, or 20 if critical, plus up to 9 from your hab modules in low Earth orbit that say so, times 1.15 or 1.25 for some projects, then plus or minus up to 3.5 at random. About S% of the people who do not support you take one step towards you, and about (S - 10)% take two. One step is enough only from Undecided and nearby views, so the gain is about S% of their share: with 50% Undecided and near, a plain success adds about 5 points. A critical failure can lose you up to (11 - Persuasion)% of your supporters, at least 1%. A failure changes nothing.
  - One step away: for The Resistance: Undecided, Humanity First, The Initiative, Project Exodus. Humanity First: The Resistance only. The Initiative: Undecided, The Resistance, The Protectorate. Project Exodus: Undecided, The Resistance, The Academy. The Academy: Undecided, Project Exodus, The Protectorate, The Servants. The Protectorate: Undecided, The Initiative, The Academy, The Servants. The Servants: The Protectorate, The Academy.
- Advise always succeeds, but ends when the next mission phase starts. To keep it, order it again each phase (10 Influence): a repeat order does that. The nation needs one of your control points. In a nation it adds the councilor's Science in percent to research, Administration in percent to IP, and a hundredth of Command to the military tech of armies and defences: Science 15 adds 15%. With several advisers, for each attribute the best counts in full, the second half, the third a third.

## Control points
- A nation has 1 to 6, more with a larger GDP. Its money, Boost, research and IP are split equally between them.
- A federation first pools the Boost and Money (Funding) of all members, and gives each a part by its number of points cubed (4 points get 8 times what 2 get). Not research, mission control or IP. `boost_month` in `get_nation` is before that: `nation_value` says what reaches you.
- Control Nation takes an unowned point. Purge takes one from another faction.
- `executive`: needed for Set National Policy. Only a faction that already holds a point in the nation can target it, unless it is the only point.
- `defended`: +10 to the defence against Purge and Crackdown (a 50% chance becomes 4%). It expires.
- `benefits_disabled`: gives its owner no income and uses no capacity. The defence against Purge is 10 lower, and 5 lower again for each other disabled point that owner has in the nation. If it is the executive, Set National Policy is not possible. A successful Crackdown causes it for 1 month (2 if critical) and ends `defended`, so D rises by 20 or more for a Purge of a defended point later in the phase.
- Capacity: `control_point_budget` in `campaign_summary` and `get_resources` has it, with the use and what is free. If it says "not known", ask the player. It is 125 by default, plus the Persuasion, Command and Administration of each active councilor, plus some projects and hab modules. One point's use grows with the nation's total GDP (not per person): (GDP in billions of dollars)^0.6 / (2 x number of points). Example: GDP of 1000 billion and 4 points gives 63.1 / 8 = 7.9 each. The game divides GDP by a constant close to one billion, and a scenario can multiply the result, so prefer the exported value. `control_point_cost` in `get_nation` is that use, per point. A disabled point uses its capacity again when it recovers. Above capacity, you pay Influence (a twelfth of the square of the excess, per month; already in `monthly_income`), and rivals' Purge and Crackdown against you get easier.

## Priorities
Each point's holder sets weights. IP collect per priority; each time the cost is reached, the effect happens once. Costs in IP:
- Economy 1: GDP per person up, inequality slightly up.
- Welfare 1: inequality down. Environment 1: sustainability up.
- Knowledge 1: education up, cohesion towards 5. Government 1: democracy up.
- Unity 2: cohesion up, education slightly down, opinion towards the point holders.
- Oppression 1 (needs a military): unrest down, less so at high democracy and not at all at 10; democracy down; cohesion down if democracy is above 5.
- Spoils 1: Money for the point holders; inequality up, democracy, sustainability and their public support down.
- Military 1: military tech up. Found Military 40. Army 60, Navy 100: both then cost IP every month.
- Funding 1: yearly Money up, to a limit. Found Space Program 50: allows Boost and Mission Control.
- Boost 2: Boost income up, more near the equator. Mission Control 25: +1, limited per region.
- Develop Nuclear Weapon 80, then 40 for each further one. Exofighter 10. Space Defenses 25 to 100 by region size.

## Resources
- Money may go below zero; the others may not. Research is spent as it comes in and is never stored.
- Influence and Operations pay for most missions. Public Campaign and Hostile Takeover cost Money, and Orbit from Earth costs Boost. Boost lifts material from Earth: 10 tonnes each to low Earth orbit, less to farther places.
- Water, Volatiles, Metals, NobleMetals and Fissiles build and supply habs and ships. Boost covers a shortfall. If Boost runs out too, your habs are easier to take.
- Mission control is a limit, not a stock. Ships, each hab's core (2, 3 or 4 by tier; 1 if automated), a few other modules and larger mine networks use it. Above it, your habs are easier to take and mishaps become possible. Founding a hab needs some free. Free capacity earns a little Money and Research.

## Research
- Three global techs run at once. All factions add to them and all get the result. The largest contributor (`leader`) picks the next tech in that slot.
- A project that you replace is paused and keeps its progress. The second project slot needs an org that grants a project, the third a hab module that does: see `project_slots` in `get_research`.
- Projects are your own. Finishing the required techs gives a chance to unlock one, not a certainty, and it may appear months later. Your average share of the research in those techs is added in percentage points (30% adds 30); council Science helps too. After a failure, the repeatable project Project Review can grant one failed project at random.

## Space and threat
- Habs: tier 1 to 3 with room for 4, 12 or 20 modules plus the core.
- `delta_v_kps` is that of the fleet's weakest ship. Below about 20, travel between planets may be impossible. Supply depots and shipyards refill it.
- `threat_lights` estimates how much of a threat the aliens think you are; it can be wrong. Hostile acts against them and a large space presence raise it.
