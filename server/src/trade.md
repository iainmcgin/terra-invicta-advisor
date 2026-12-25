How the other factions price a trade: read from the game's code (1.0.65), which shows no price. `trade_value` works it out for a deal; the words in the trade window count for more. A trade is opened by a Contact mission or by their own offer.

WHAT A RESOURCE IS WORTH TO THEM
Base value of one x what the faction wants x their need x 0.6.
- Base values: Money 5, Influence 10, Operations 10, Boost 30, Water 5, Volatiles 5, Metals 5, Noble metals 20, Fissiles 50. Boost falls to 5 once Mars has more than 15 bases.
- Want: each faction has fixed numbers for Money (x 0.7 on top), Influence and Operations. For Boost and space resources it is how much it wants space facilities x space forces, and Boost x 3 on top. Boost counts double for one that loses no space resource a month. A value can be higher at times.
- Need: days of stock = (stock + a spare amount) / (use a day + a spare amount). Few days, compared with 180 and with their other stocks, make it dear; many make it cheap. A stock four times as long is worth about a third.
- Use a day is over 1.5 years: what they spent, their costs, and also one-off gains such as Spoils. So Money can be dear to a faction that holds thousands.
- Size: a large amount is priced in parts, and each part that they get fills their stock and is worth less. A large payment of one thing buys little more than a small one.
- A stock of exactly 0: they pay almost nothing for it, though they lack it. A small stock pays best.

WHAT THEY GIVE
At most 40% of a stock, in whole numbers, and less of the rarest things. Of Boost, no more than about 30% of what they gained in half a year either, less what they traded away in that time. Of orgs, at most 2 more than they get. No orgs that leave them less than 60% of an income, or with more mission control in use than they have; what the orgs that they get bring counts against it. An org that a councilor of theirs needs, or that you may not have, is not in the window.

WHEN THEY ACCEPT
- They must gain by their own count. What they give counts for more: x distrust, usually 1.05 to 2.
- Of what both sides gain, they want a part: 30% at low distrust, up to 49% at high. Your side is counted with your own stocks, so what you are short of costs you more: a thing you badly need makes the deal look good for you, and they ask for more.
- If you lose by that count, they always agree.
- Distrust grows with the distance between the ideologies and as a war comes near. A truce takes the war out. It is higher against the strongest faction, and lower from it.
- Resources, orgs, projects, habs and treaties are counted apart. A kind in which a side loses counts three times: set orgs against orgs, not against resources.

WHAT AN ORG IS WORTH
Twice the sum of: 50; half a year of its income, priced as resources; 50 for each point of Persuasion, Command, Security, Investigation and Espionage, 100 of Science, 450 of Administration (some x what the faction wants; at times Investigation counts up to 5 times and Espionage up to 4 times as much); 100 for each mission; 200 for mission control and 1000 for a project slot, but one alone counts for almost nothing; 1000 x a research bonus and 2000 x a mining bonus (0.1 is 10%); 100 x priority bonuses; a tenth of the cost of a project that they do not have. Its price, stars and requirements do not count. So Administration is by far the dearest, and a cheap org with it buys much. But it also gives YOU control point capacity.

WHO HAS AN ORG
You see the orgs of others only in a trade window (all that can be traded now), in the panel of a councilor whose details you know, and among the targets of a mission that takes orgs. The server remembers them with the day: `trade_value` with `find` (an attribute, an income, a mission, a name) says who had one, when, and which of yours buys it. An org that a later window does not list can still be theirs. A faction that you have not seen can have any: a Contact mission shows them.

WHAT TO DO
- Look at their stocks (`get_resources`), or call `trade_value` with only the faction.
- Pay with what they have little of, but not none. Ask for what they have plenty of.
- Make several kinds of small payments rather than one large one.
- An org brings you income and control point capacity each month, and both go with it: compare before you give one.
- Do not give what you lose each month. If you send up water with Boost, get water before you sell Boost.
- A try in the window costs nothing until you confirm it, and it tells more than any count here. Put a borderline deal on the table as it is. If they accept, ask for a little more until they refuse, then one step back. If a deal looks unlikely, begin with less than the count says and add in small steps until they accept: so you pay no more than you must. Confirm only if it is worth it to you: that they accept says nothing of that.
- Each deal of yours that stays on the table for some seconds is remembered with its answer, and `trade_value` learns from it. An offer that they made is not: they keep to it whatever it is worth to them, until you change it.
