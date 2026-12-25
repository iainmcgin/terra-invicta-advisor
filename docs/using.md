# What the advisor can answer, and its limits

## What you can ask

- "How is my campaign going?" Date, resources, nations held, councilors, known threats.
- "What is happening in Japan?" Economy, politics, control points, wars and armies.
- "What should I research next?" Global techs, your projects, and those you can start.
- "How far away is that project?" The techs and projects left before it, their cost, and the months at
  your current research.
- "Who should run Control Nation, and where?" The odds of success, with and without spending.
- "Which missions should my councilors do together?" The set with the highest total chance, weighted
  by what you say each mission is worth, within your resources.
- "Can I afford another control point?" Your control point capacity, what is used, and what each
  nation's points cost.
- "What did my last missions achieve?" The game's mission log, and what it reported of others.
- "Can I still lead this tech?" Each faction's points in the global techs, and what is left.
- "What does a base on the Moon cost, and has it been surveyed?" Surveys, sites and their output, and the
  Boost, Money and days of a probe, a first base or a first station from Earth.
- "Which orgs can I buy?" "What should this councilor spend XP on?" Prices, bonuses, and who can take an org.
- "Which enemy fleets do I know of?" Known habs and fleets, and known councilors.
- "When can I afford this org?" "What runs out first?" A forecast from your stocks and income today.
- "Which of my nations has the most unrest?" "How many control points does each faction hold?" Nations,
  councilors, habs, fleets and factions, filtered, sorted and totalled.
- "Should I build this here?" "Is this a good target?" It sees which screen you have open, what you have
  selected, and the mission you are assigning, also while the game is paused.
- "What does this hab module do?" The game's rules for techs, projects, hab modules and missions.
- "I want to do all this in one phase. Can I?" It adds up a whole plan, and says what cannot be paid, is not
  possible, or goes over a limit.
- "A new phase starts. What matters?" What changed and what ends soon, your limits, and options for each councilor.
- "What does France really bring me?" What reaches you after a federation has shared it, and what one more
  Boost made there brings.
- "What would it take to get Boost from the Congo?" The investment points and months, compared with the best nation
  that you hold. The same for money, research and armies.
- "Would they take this trade?" "What should I pay with?" An estimate by the game's own formula, as a range,
  because what others spend is hidden.
- "How do I reduce unrest?" "What is a control point?" The game's own explanations: its codex,
  tooltips and rule constants. Topics the codex still hides from you are left out.

### The tools behind it

The assistant chooses these itself. All but `notes` only read, and none can change
the game.

| Tool | What it answers |
|---|---|
| `campaign_summary` | The campaign at a glance: date, faction, nations, councilors, threats, research |
| `briefing` | The start of a mission phase in one answer: changes, what ends soon, limits, your habs, open decisions, and options for each councilor. With `targets`: the best missions against those |
| `check_plan` | Whether a whole plan can be paid and is possible: missions, launches, investments and orgs together |
| `get_nation` | One nation: economy, investment points, politics, its federation, and each control point with its priorities |
| `nation_value` | What a nation really brings you, after its federation has shared Boost and Money, and what one more would |
| `nation_potential` | The investment points and months to raise a nation to a goal, or the nations where that is quickest |
| `get_research` | Global techs and who leads them, your projects, and what you can start. `include` adds the long lists |
| `get_councilors` | Your councilors in short, the org market, and others you know of. `include` adds missions, orgs or every offer for XP |
| `search_log` | Everything the game told you, as far back as the server has kept it: results of missions with their reports, attacks, coups, new habs. Also what you assigned in each phase, and your notes. By words, dates, kind or nation |
| `get_habs` | Known habs and fleets, with modules being built and arrival dates, and alien sites on Earth |
| `get_space_bodies` | Surveys, sites for bases and their output, the price of a first base at each, and launch costs from Earth |
| `get_resources` | Your stocks, incomes, limits and objectives, and a line for each other faction. `include` gives those in full |
| `evaluate_mission` | The odds of a mission: all your councilors against one target, one councilor's best targets, or a short list of the best for a councilor or a mission |
| `plan_missions` | The best set of missions for all councilors together |
| `forecast_resources` | When you can afford something, and what runs out. Also for a rival, as far as you see its stocks |
| `research_path` | What is left before a tech or project, with cost and months |
| `next_techs` | The global techs you can pick now, and what each leads to |
| `changes` | What changed since an earlier date, for all or one faction or nation, with the public opinion of every faction, from the history that the server keeps while it runs |
| `rivals` | What each rival has, is short of and has done, with what that can mean |
| `trade_value` | Whether another faction would accept a trade and why, what to pay with or ask for, what they lack, and which orgs to swap. Also which faction was seen with an org, and when |
| `notes` | Your strategy, decisions and goals, and the advisor's predictions, kept between chats, so that a new chat goes on where the last one stopped. The only tool that writes, and only in the server's own folder |
| `query` | Filters, sorts and totals nations, councilors, habs, fleets, factions, and techs and projects |
| `get_open_screen` | What you have open and selected now, also while paused, and the mission you are assigning |
| `lookup_template` | The game's rules for one tech, project, hab module, mission or trait |
| `lookup_rules` | The game's own explanation of a rule, a primer, and texts on strategy, the choices in a phase and coaching |

## What it cannot do

- **It changes nothing in your campaign.** It gives no orders and presses no buttons.
- **It takes no input.** The mod writes files. It never reads instructions, and opens no network port.
- **It does not see more than you do.** A value your screens hide is reported as unknown. A hab,
  fleet or councilor that you have not detected is left out.

Unity Mod Manager, which loads the mod, is a separate program by other people. It does go online:
[building.md](building.md#install) says when, under "Network".

## Known limits

- **Age of the data.** The file refreshes about every 5 seconds, but not while the game plans the
  other factions' missions. Every answer says how old its data is.
- **Mission odds are only for your own councilors, and are only worked out in the mission phase.**
  Afterwards you get the last ones, with their date.
- **Some odds can be missing.** The mod works out at most 20,000 chances at a time, so with very many
  councilors, missions and targets it leaves some out. The answer says so.
- **A few late missions never have odds.** Listing their targets could use up some of the game's random
  numbers. They always succeed, so there are no odds to miss.
- **Launch costs are for a probe, a first base and a first station only.** A first base has its price at each
  free site of a surveyed body. A station has only the one for the orbit that needs the least Boost. Further hab
  modules and ships are not covered.
- **A free site is known only on a surveyed body.** If a site is taken by a base that you have not detected, you get
  no more than that.
- **No screen lists all orgs of another faction.** You get those of councilors that you know in detail, those that your
  councilors could take over, and in a trade those that can be traded. The server remembers each with the day on
  which it was seen. An org can have moved since then, and a faction that you have not seen can have any.
- **`trade_value` is an estimate.** What a rival spends is hidden, and the numbers were fitted to one faction. It gets
  better as you try deals: while the trade window is open, the server keeps each deal of yours that stays on the table for
  some seconds, with the answer, for 92 days of the game. A try costs nothing until you confirm it.
- **What-if answers for a nation are estimates.** They hold its investment points constant, use the default
  costs, and leave out bonuses to priorities, which make it quicker. The game's formula for education was read in its
  code and not checked in play.
- **The game forgets its log, and the server keeps it.** After a save is loaded the game has lost the full
  reports of earlier messages. `search_log` still has those that the server saw, and says from when it
  has kept them.
- **A new chat knows only what was recorded.** Tell the assistant when you agree to a strategy or a
  decision, and to note it with what would change it.
- **The history has gaps.** The server records only while it runs, and your assistant starts and stops it. Nothing is
  recorded while the assistant is closed. After you load an older save, records from later than that are no
  longer used. If a tool cannot find or write its folder, the answer says so.
- **Lookups use the standard names.** Some starting scenarios rename a few techs and projects.
