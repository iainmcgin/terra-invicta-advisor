//! The twenty-five MCP tools: their schemas, and how each call becomes an answer.

use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex, PoisonError};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};

use crate::briefing;
use crate::campaign;
use crate::changes;
use crate::check_plan;
use crate::continuity;
use crate::contract::{Odds, Snapshot};
use crate::councilors;
use crate::forecast;
use crate::history::book::Chronicle;
use crate::history::notes::{Kind, Notes};
use crate::history::{History, Past};
use crate::missions;
use crate::mod_version;
use crate::nation_potential;
use crate::nation_value;
use crate::notes;
use crate::odds::evaluate_mission;
use crate::open_screen;
use crate::priorities::Priorities;
use crate::query;
use crate::research::{next_techs, research_path};
use crate::rivals;
use crate::rules;
use crate::search_log;
use crate::space_bodies;
use crate::store::{DATED_IN_THE_FUTURE, Loaded, STALE_AFTER_SECONDS, Store, StoreError};
use crate::templates::{TemplateType, Templates};
use crate::trade_value;
use crate::unidentified::Numbers;

/// What every client reads first. Claude Code cuts it after 4,096 characters, and older versions
/// after 2,048 (code.claude.com/docs/en/mcp), so what matters most comes first.
const INSTRUCTIONS: &str = concat!(
    "One Terra Invicta campaign, limited to what your faction can see. Only `notes` writes, in the \
    server's own folder. `unknown` lists fields with no value here: hidden from you, not ready yet, \
    not covered, or failed to read. A null not listed means none. Check `stale`, `errors`, \
    `odds_errors`, `mod_warning`. `left_out` says where the rest is.\n\n",
    "A chat or phase starts: `briefing`, its `continuity` first (also in `campaign_summary`). Keep \
    to the strategy and open decisions unless a fact has changed: see `look_again_if`. To advise \
    otherwise, say first what was decided, which fact changed, why the new advice is better. No \
    strategy: say so, propose one from the goals and `search_log`. After a phase, record in `notes` \
    what the player agreed to.\n\n",
    "Put ALL proposed actions into one `check_plan`: it adds them to the missions already assigned \
    (newest in `get_open_screen`). `evaluate_mission` counts only its own mission. Say what is not \
    known, and ask.\n\n",
    "Before any advice, call `lookup_rules` without a query, then for each rule you use: trust it \
    over your memory. Before a phase, with `strategy` and `decisions`, once per chat. Name two to \
    four missions, with one reason each; what you ruled out only when asked.\n\n",
    "Which tool:\n\
    - \"this\", \"here\", what to do now: `get_open_screen`.\n\
    - What happened: `search_log`; what differs: `changes`.\n\
    - Another faction: `rivals`; trades, orgs: `trade_value`.\n\
    - Missions: `plan_missions`.\n\
    - What a nation brings: `nation_value`; could: `nation_potential`.\n\
    - Lists, counts, techs (`research`): `query`.\n\
    - Tech to push: `race` in `get_research`; next: `next_techs`; cost: `research_path`; \
    effects: `lookup_template`.\n\
    - Bases: `get_space_bodies`.\n\n",
    include_str!("primer-short.md"),
);

const TEMPLATE_TYPES: [&str; 5] = ["tech", "project", "hab_module", "mission", "trait"];

/// A tool that panics, so that a test can follow a panic through `call_tool`.
#[cfg(test)]
const PANICKING_TOOL: &str = "panic_for_a_test";

/// The MCP server: an `rmcp` [`ServerHandler`] with all the tools. Start it with
/// `ServiceExt::serve`.
///
/// Every call reads the files again, and blocks its thread until the answer is ready.
pub struct Advisor {
    store: Store,
    templates: Templates,
    history: Arc<History>,
    numbers: Mutex<Numbers>,
}

/// A call's arguments: only those the tool declares, with every required one.
#[derive(Default)]
struct Arguments<'a> {
    texts: BTreeMap<&'static str, &'a str>,
    /// The parts named in an argument that takes a list.
    include: Vec<&'a str>,
}

impl<'a> Arguments<'a> {
    fn get(&self, name: &str) -> Option<&'a str> {
        self.texts.get(name).copied()
    }

    /// Returns an argument that `parse_arguments` requires.
    fn required(&self, name: &str) -> &'a str {
        self.texts[name]
    }
}

struct Argument {
    name: &'static str,
    description: &'static str,
    required: bool,
    /// The only values accepted, if the argument is limited to a few.
    choices: &'static [&'static str],
    /// Whether it takes several of the choices. They arrive in `Arguments::include`.
    list: bool,
}

impl Argument {
    const fn required(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            description,
            required: true,
            choices: &[],
            list: false,
        }
    }

    /// Creates an argument for the parts that a tool leaves out unless they are named.
    const fn include(choices: &'static [&'static str], description: &'static str) -> Self {
        Self {
            choices,
            list: true,
            ..Self::optional("include", description)
        }
    }

    const fn optional(name: &'static str, description: &'static str) -> Self {
        Self {
            required: false,
            ..Self::required(name, description)
        }
    }
}

/// How a tool is answered.
enum Source {
    /// From the snapshot. `answer` wraps every such answer alike, so that no
    /// tool can leave out the failed reads.
    Campaign(fn(&Advisor, &Snapshot, &Arguments) -> Result<Value, String>),
    /// Like `Campaign`, for a tool whose arguments are not all strings.
    Missions,
    /// From the game's rules files, with the snapshot if it loads.
    Template,
    /// From the game's explanations of its rules, likewise.
    Rules,
    /// From the snapshot, with arguments and a schema of its own.
    Forecast,
    /// Likewise.
    Query,
    /// Likewise, and from the history that the server keeps.
    History(fn() -> JsonObject, FromHistory),
    /// The server's own notes. The only tool that changes them.
    Notes,
    /// From the snapshot and whatever else the tool asks the advisor for, with a schema of
    /// its own.
    Planning(fn() -> JsonObject, FromAdvisor),
}

type FromAdvisor = fn(&Advisor, &Snapshot, &JsonObject) -> Result<Value, String>;

/// Answers from the history, or from the reason why there is none. The next arguments are why it is
/// not kept, and the texts of the open goals.
type FromHistory = fn(
    &Snapshot,
    &JsonObject,
    Result<Past, String>,
    Option<String>,
    &[String],
    &Chronicle,
) -> Result<Value, String>;

struct Spec {
    name: &'static str,
    description: &'static str,
    arguments: &'static [Argument],
    source: Source,
}

const FACTION: Argument = Argument::optional("faction", "Only what belongs to this one.");

const TOOLS: [Spec; 25] = [
    Spec {
        name: "briefing",
        description: briefing::DESCRIPTION,
        arguments: &[],
        source: Source::Planning(briefing::schema, |advisor, s, given| {
            let targets = briefing::parse(given)?;
            advisor.history.observe(&advisor.store);
            let notes = advisor.history.notes(s);
            let goals = open_goals(notes.as_ref().ok());
            let chronicle = advisor.history.chronicle(&advisor.store, s);
            let changes = advisor.history.read(s, |past, problem| {
                changes::changes(s, &JsonObject::new(), past, problem, &goals, &chronicle)
            });
            let odds = advisor.odds().map_err(odds_error);
            Ok(briefing::briefing(
                s,
                &briefing::Sources {
                    odds: odds.as_ref().map(|odds| &odds.value).map_err(Clone::clone),
                    changes,
                    continuity: continuity::continuity(s, &notes, &chronicle, continuity::LENGTH),
                    targets,
                    plans: &continuity::plans(s, &notes),
                },
            ))
        }),
    },
    Spec {
        name: "campaign_summary",
        description: "`continuity` first, as in `briefing`. Then the date, your resources, `control_point_budget`, nations, councilors, known alien \
    threats, research. In `nations`, `control_points` names those of yours that are \
    not defended or have `benefits_disabled`; `other_nations` counts nations left out. \
    `threat_lights` is 0 to 5, 5 the highest. `left_out` says which tool has more. Only \
    what your faction can see.",
        arguments: &[],
        source: Source::Campaign(|advisor, s, _| {
            advisor.history.observe(&advisor.store);
            let notes = advisor.history.notes(s);
            let chronicle = advisor.history.chronicle(&advisor.store, s);
            let continuity = |room| continuity::continuity(s, &notes, &chronicle, room);
            Ok(campaign::campaign_summary(s, Some(&continuity)))
        }),
    },
    Spec {
        name: "get_nation",
        description: "One nation in full. `control_point_cost` is the capacity that each control point there uses. \
    `investment_points_month` is split equally between the control points; each spends its share \
    by the weights in `priorities` (not listed: 0). A mission changes only `unrest`, not \
    `unrest_rest_value`, so it drifts back. `direct_investment` is known here only where you \
    hold a control point; without one, it does not mean that you cannot invest. It has the \
    `cost` of one investment point per priority, and how many you `can_buy`, whether or not you \
    can pay; all factions and priorities share `direct_investment_left`, until January. \
    `boost_month` and `funding_month` are BEFORE the federation shares them. Only the `_shared` \
    ones are divided by the control points: `nation_value` gives your part. `priority_progress` \
    not listed: none, or not open. A higher `sustainability` is better. Only what your \
    faction can see.",
        arguments: &[Argument::required("nation", "The nation's name or id.")],
        source: Source::Campaign(|_, s, args| campaign::get_nation(s, args.required("nation"))),
    },
    Spec {
        name: "nation_value",
        description: nation_value::DESCRIPTION,
        arguments: &[],
        source: Source::Planning(nation_value::schema, |advisor, s, given| {
            nation_value::nation_value(s, given, &Priorities::read(&advisor.templates.dir))
        }),
    },
    Spec {
        name: "nation_potential",
        description: nation_potential::DESCRIPTION,
        arguments: &[],
        source: Source::Planning(nation_potential::schema, |advisor, s, given| {
            let priorities = Priorities::read(&advisor.templates.dir);
            nation_potential::nation_potential(s, given, &priorities)
        }),
    },
    Spec {
        name: "get_research",
        description: "Global techs, your projects, and those available to you. `visible_projects` includes locked \
    ones. A long list is only counted in `left_out`, unless you name it in `include`. \
    `project_slots`: with `needs_pick` in one, start a project there and pause none; a closed \
    one opens with an org or hab module that grants a project. `paused` projects keep their \
    progress; a finished one stays in its slot until you pick another. Whoever gave the most to \
    a tech picks the next one in its slot: in `race`, `can_lead_at_the_end` means possible, not \
    likely. The pace of rivals is not known. `my_weight` (0 to 3) is what the player set, \
    `my_share` the part of all research that this gives.",
        arguments: &[Argument::include(
            &campaign::NAME_LISTS,
            "Lists to give in full.",
        )],
        source: Source::Campaign(|_, s, args| Ok(campaign::get_research(s, &args.include))),
    },
    Spec {
        name: "get_councilors",
        description: "Your councilors and the others you know of. `traits` with a value and also in `unknown` is a \
    partial list. `unidentified`: the `target` number for missions is \
    given only where it is surely the same person. `xp` is what one can still spend, `upgrades` \
    what it buys now and at the `next` price. `my_orgs`: your pool and your market. By \
    `include`: `augmentations` (every offer), `missions`, `orgs` (all of each). Limited to what \
    your faction can see.",
        arguments: &[
            FACTION,
            Argument::include(&councilors::PARTS, "Parts to give in full."),
        ],
        source: Source::Campaign(|advisor, s, args| {
            let odds = advisor.odds().ok();
            let odds = odds.as_ref().map(|odds| &odds.value);
            councilors::get_councilors(s, args.get("faction"), &args.include, odds)
        }),
    },
    Spec {
        name: "search_log",
        description: search_log::DESCRIPTION,
        arguments: &[],
        source: Source::Planning(search_log::schema, |advisor, s, given| {
            advisor.history.observe(&advisor.store);
            let notes = advisor.history.notes(s);
            let chronicle = advisor.history.chronicle(&advisor.store, s);
            search_log::search_log(s, given, &chronicle, notes.as_ref())
        }),
    },
    Spec {
        name: "get_habs",
        description: "Known habs, one line each (id, name, owner, tier and type, place, modules, what is being \
    built), and fleets. A fleet with a null `location` that is not in `unknown` is in transit. \
    If a transfer has two legs, `destination` is the end of the first and `arrival` the date of \
    the second. With the aliens as `faction`, `known_sites` has their activity on Earth. Late in \
    a campaign, pass `faction`. Only what your faction can see.",
        arguments: &[FACTION],
        source: Source::Campaign(|_, s, args| campaign::get_habs(s, args.get("faction"))),
    },
    Spec {
        name: "get_space_bodies",
        description: "Surveys done and under way, sites taken, and what a probe, a first base (outpost) or a first \
    station (platform) costs to launch from Earth, with the days until it is done. A base has no \
    price before your own finished survey. Without `body`: those that you can act on now. With \
    it: also each site with its monthly output (a range before the survey) and its moons. \
    `free`: no base there. Only what your faction can see.",
        arguments: &[Argument::optional("body", "Its name or id, such as Luna.")],
        source: Source::Campaign(|_, s, args| space_bodies::get_space_bodies(s, args.get("body"))),
    },
    Spec {
        name: "get_resources",
        description: "`control_point_budget` (capacity, use, free), your stocks, incomes, mission control and \
    `objectives`, and a line for each rival: stock (income a month), where the game shows them \
    to you. What a line does not name is none. (?), in full `monthly_income_not_ready`, is not \
    hidden: the game works it out by the next day. Only what your faction can see.",
        arguments: &[Argument::include(
            &campaign::RESOURCE_PARTS,
            "What to give in full.",
        )],
        source: Source::Campaign(|_, s, args| Ok(campaign::get_resources(s, &args.include))),
    },
    Spec {
        name: "evaluate_mission",
        description: "The chance that your councilors succeed at a mission. With `mission` and `target`: all who \
    have it, the best first, and why others have no odds. With `mission` and `councilor`: the \
    best 10 of `targets_ranked`. Only one of the two: a short list of the best targets. \
    `extra_influence_lost_a_month` comes on top of today's loss, `at_most` if a Coup gives more \
    points or your disabled points recover. The odds are precomputed, only rewritten during the mission phase, so a large `odds_age_seconds` is normal. The spends go up to what was affordable when the odds were computed; some steps can be missing. `worked_out`: \
    by the mod, rarely 0.01 off. Odds can be missing, usually because the sweep ran out of evaluations, or because the game changed or a value could not be read (`odds_errors`): the mission screen shows the chance. A few late missions are never evaluated. A negative \
    target id is valid only until the next odds are written, and never matches one from \
    `get_councilors`; a name such as \"Unknown (Oslo, Norway)\" works if only one is there.",
        arguments: &[
            Argument::optional("councilor", "One of yours, by name or id."),
            Argument::optional("mission", "Its name or dataName, not an id."),
            Argument::optional("target", "The target's name or id."),
        ],
        source: Source::Campaign(mission_odds),
    },
    Spec {
        name: "plan_missions",
        description: "The best set of missions for all your councilors at once, by the highest sum of weight x \
    chance, less a small `price` for resources spent. You say which are worth doing and how \
    much: it has no opinion on that (read `decisions` in `lookup_rules`). Gives the best plan, up to two others, and why each \
    other entry was left out. `proven_best` is about the search only: `may_be_missing` lists \
    odds and amounts that were not available. `replaces` is a mission already assigned that \
    would be lost, and its value is not counted: add it to `wanted` to weigh it. \
    `control_points` is the use of capacity if every mission succeeds, and the Influence lost a \
    month: read it before you advise the plan. Missions assigned in this phase are already paid. The odds are only rewritten during the mission phase.",
        arguments: &[],
        source: Source::Missions,
    },
    Spec {
        name: "check_plan",
        description: check_plan::DESCRIPTION,
        arguments: &[],
        source: Source::Planning(check_plan::schema, Advisor::check_plan),
    },
    Spec {
        name: "lookup_template",
        description: "The game's rules for one tech, project, hab module, mission or councilor trait (of a \
    councilor that you can see). Some fields are left out, a mission's list of modifiers may be incomplete, and costs and income may also be incomplete. Research costs are base costs; \
    `get_research` gives this campaign's cost for what is being researched. `effects`: the \
    game's own text. Go by the text, because a number in an id can be wrong; `exact` is there if \
    the text rounds a lot, and null means that the game shows none. A project with \
    `completed_before` can be done again. A mission's `description` often says nothing of gain \
    or risk. Names are matched in English.",
        arguments: &[
            Argument {
                choices: &TEMPLATE_TYPES,
                ..Argument::required("type", "The kind of record.")
            },
            Argument::required("name", "Its name or dataName, not an id."),
        ],
        source: Source::Template,
    },
    Spec {
        name: "research_path",
        description: "Each unfinished prerequisite of a tech or project in an order that works, and the thing \
    itself, with cost and points left, and the months if all your research went into this path \
    alone, which is not a date. A project unlocks by chance after its prerequisites, and that \
    wait is not in the months. `at_least`: a part is unknown, so points and months are minimums. \
    The totals cover all of a path that is cut. Only what your faction can see: if \
    something the game does not show yet is needed, the answer says only that.",
        arguments: &[
            Argument::required("target", "Its English name or dataName."),
            Argument::optional(
                "research_per_month",
                "Such as \"450\". Default: your income.",
            ),
        ],
        source: Source::Campaign(|advisor, s, args| {
            research_path(
                &advisor.templates,
                s,
                args.required("target"),
                args.get("research_per_month"),
            )
        }),
    },
    Spec {
        name: "next_techs",
        description: "Every global tech that can be picked now, with category, cost, effects, and what it leads \
    to. `opens`: what only it still holds back. `also_needed_for`: what needs it and something \
    else. With `name`: one tech or project, whatever its status. No `effects` means that the \
    game shows none, or that `cut` says there was no room. It has no opinion on which is best.",
        arguments: &[Argument::optional(
            "name",
            "A tech or project, to see only what that one leads to. In English.",
        )],
        source: Source::Campaign(|advisor, s, args| {
            next_techs(&advisor.templates, s, args.get("name"))
        }),
    },
    Spec {
        name: "lookup_rules",
        description: "The game's own explanation of a rule: codex, tooltips and rule constants of the installed \
    game. Without a query: a primer and the list of topics. For you: `strategy` (what to aim for), `decisions` (every choice in a phase), `coaching`. A full \
    title gives that topic; other words search the text. General rules: other tools have this campaign's values. `stale` does not make a rule wrong: the newest topics may be \
    missing. Only what your faction can see: some topics are found only after certain \
    research.",
        arguments: &[
            Argument::optional(
                "query",
                "A topic's title, or words to search for. In English.",
            ),
            Argument::optional("part", "Of a topic that was cut, such as \"2\"."),
        ],
        source: Source::Rules,
    },
    Spec {
        name: "forecast_resources",
        description: forecast::DESCRIPTION,
        arguments: &[],
        source: Source::Forecast,
    },
    Spec {
        name: "query",
        description: query::DESCRIPTION,
        arguments: &[],
        source: Source::Query,
    },
    Spec {
        name: "get_open_screen",
        description: open_screen::DESCRIPTION,
        arguments: &[],
        source: Source::Campaign(|advisor, s, _| {
            open_screen::open_screen(s, advisor.store.screen())
        }),
    },
    Spec {
        name: "changes",
        description: changes::DESCRIPTION,
        arguments: &[],
        source: Source::History(changes::schema, changes::changes),
    },
    Spec {
        name: "rivals",
        description: rivals::DESCRIPTION,
        arguments: &[],
        source: Source::History(rivals::schema, |s, given, past, problem, _, _| {
            rivals::rivals(s, given, past, problem)
        }),
    },
    Spec {
        name: "trade_value",
        description: trade_value::DESCRIPTION,
        arguments: &[],
        source: Source::Planning(trade_value::schema, |advisor, s, given| {
            advisor.history.observe(&advisor.store);
            let chronicle = advisor.history.chronicle(&advisor.store, s);
            let screen = advisor.store.screen().ok().map(|screen| screen.value);
            let templates = &advisor.templates.dir;
            let screen = screen.as_ref();
            let seen = advisor.history.orgs(s, screen);
            let answers = advisor.history.answers(s);
            let payments = &chronicle.payments;
            trade_value::trade_value(s, given, templates, screen, payments, &seen, &answers)
        }),
    },
    Spec {
        name: "notes",
        description: notes::DESCRIPTION,
        arguments: &[],
        source: Source::Notes,
    },
];

fn open_goals(notes: Option<&Notes>) -> Vec<String> {
    let notes = notes.iter().flat_map(|notes| &notes.notes);
    let goals = notes.filter(|note| note.kind == Kind::Goal && note.is_open());
    goals.map(|note| note.now().text.clone()).collect()
}

fn mission_odds(advisor: &Advisor, s: &Snapshot, args: &Arguments) -> Result<Value, String> {
    from_odds(advisor, |odds| {
        let target = args.get("target");
        let councilor = args.get("councilor");
        let lookup = |name: &str| {
            advisor
                .templates
                .lookup(TemplateType::Mission, name, Some(s))
        };
        evaluate_mission(s, odds, councilor, args.get("mission"), target, &lookup)
    })
}

/// Returns an answer from the odds file, which also says how old that file is.
fn from_odds(
    advisor: &Advisor,
    answer: impl FnOnce(&Odds) -> Result<Value, String>,
) -> Result<Value, String> {
    let odds = advisor.odds().map_err(odds_error)?;
    let age = odds.age_seconds;
    let future = odds
        .clocks_disagree
        .then(|| format!("The odds file is {DATED_IN_THE_FUTURE}"));
    match answer(&odds.value) {
        Ok(mut answer) => {
            answer["odds_age_seconds"] = json!(age);
            if let Some(warning) = future {
                answer["odds_clock_warning"] = json!(warning);
            }
            Ok(answer)
        }
        Err(message) => {
            let date = odds.value.game_date;
            Err(match future {
                Some(warning) => format!("{message} The odds are dated {date}. {warning}"),
                None => format!(
                    "{message} The odds are dated {date} and were written {age} seconds ago."
                ),
            })
        }
    }
}

/// Returns the message of a `StoreError` for the odds. A missing file has a message of its own: the
/// snapshot has loaded by then, so the folder is right and a campaign is or was loaded.
fn odds_error(error: StoreError) -> String {
    match error {
        StoreError::Missing { path } => format!(
            "{} does not exist. Mission odds are written during the mission phase, after a \
             campaign is loaded. Ask again during the next mission phase.",
            path.display()
        ),
        error => error.to_string(),
    }
}

/// Adds what every answer built from a snapshot carries. A refusal says what may have caused it:
/// failed reads, and data that is out of date.
fn wrap(snapshot: &Loaded<Snapshot>, data: Result<Value, String>) -> Result<Value, String> {
    let Snapshot {
        game_date, errors, ..
    } = &snapshot.value;
    let age = snapshot.age_seconds;
    let stale = age > STALE_AFTER_SECONDS || snapshot.clocks_disagree;
    let future = snapshot
        .clocks_disagree
        .then(|| format!("The snapshot is {DATED_IN_THE_FUTURE}"));
    match data {
        Ok(data) => {
            let mut answer = json!({
                "game_date": game_date.to_string(),
                "snapshot_age_seconds": age,
                "stale": stale,
                "errors": errors,
                "data": data,
            });
            if let Some(warning) = future {
                answer["clock_warning"] = json!(warning);
            }
            if let Some(warning) = mod_version::warning(&snapshot.value) {
                answer["mod_warning"] = json!(warning);
            }
            Ok(answer)
        }
        Err(mut message) => {
            if let Some(warning) = future {
                message.push_str(&format!(" {warning}"));
            } else if stale {
                message.push_str(&format!(
                    " The snapshot is stale: it is {age} seconds old, from game date {game_date}."
                ));
            }
            if !errors.is_empty() {
                message.push_str(&format!(" Errors in the snapshot: {}.", errors.join("; ")));
            }
            Err(message)
        }
    }
}

fn parse_arguments<'a>(spec: &Spec, given: &'a JsonObject) -> Result<Arguments<'a>, String> {
    let tool = spec.name;
    let mut arguments = Arguments::default();
    // An argument under a wrong name must not be dropped: without its filter,
    // the answer would look like the one asked for.
    for (name, value) in given {
        let Some(argument) = spec.arguments.iter().find(|a| a.name == name) else {
            return Err(format!("{tool} takes no `{name}` argument."));
        };
        match value {
            Value::Null => {}
            _ if argument.list => {
                // One alone is as clear as a list of one.
                let one = std::slice::from_ref(value);
                for item in value.as_array().map_or(one, Vec::as_slice) {
                    let choice = item.as_str().filter(|item| argument.choices.contains(item));
                    arguments.include.push(choice.ok_or_else(|| {
                        let choices = argument.choices.join(", ");
                        format!("{item} is not one of the parts for `{name}`: {choices}.")
                    })?);
                }
            }
            Value::String(value) => {
                arguments.texts.insert(argument.name, value);
            }
            _ => return Err(format!("`{name}` must be a string.")),
        }
    }
    match spec
        .arguments
        .iter()
        .find(|a| a.required && !arguments.texts.contains_key(a.name))
    {
        Some(missing) => Err(format!("{tool} needs `{}`.", missing.name)),
        None => Ok(arguments),
    }
}

impl Advisor {
    #[must_use]
    pub fn new(store: Store, templates: Templates, history: Arc<History>) -> Self {
        Advisor {
            store,
            templates,
            history,
            numbers: Mutex::new(Numbers::new()),
        }
    }

    /// Reads the odds, with the server's own numbers for unidentified targets.
    fn odds(&self) -> Result<Loaded<Odds>, StoreError> {
        let mut odds = self.store.odds()?;
        let mut numbers = self.numbers.lock().unwrap_or_else(PoisonError::into_inner);
        numbers.give(&mut odds.value);
        Ok(odds)
    }

    fn answer(&self, tool: &str, given: &JsonObject) -> Result<Value, String> {
        #[cfg(test)]
        assert!(tool != PANICKING_TOOL, "sentinel");
        let spec = TOOLS
            .iter()
            .find(|spec| spec.name == tool)
            .ok_or_else(|| format!("There is no tool named \"{tool}\"."))?;
        let snapshot = || self.store.snapshot().map_err(|e| e.to_string());
        match spec.source {
            Source::Campaign(data) => {
                let arguments = parse_arguments(spec, given)?;
                let snapshot = snapshot()?;
                wrap(&snapshot, data(self, &snapshot.value, &arguments))
            }
            Source::Planning(_, data) => {
                let snapshot = snapshot()?;
                wrap(&snapshot, data(self, &snapshot.value, given))
            }
            Source::Template => {
                let arguments = parse_arguments(spec, given)?;
                self.lookup_template(arguments.required("type"), arguments.required("name"))
            }
            Source::Rules => self.lookup_rules(&parse_arguments(spec, given)?),
            Source::Missions => self.plan_missions(given),
            Source::Forecast => {
                let snapshot = snapshot()?;
                wrap(&snapshot, forecast::forecast(&snapshot.value, given))
            }
            Source::Query => {
                let snapshot = snapshot()?;
                let answer = query::query(&self.templates, &snapshot.value, given);
                wrap(&snapshot, answer)
            }
            Source::History(_, data) => {
                // This comes first, so that the campaign is known also right after a load.
                self.history.observe(&self.store);
                let snapshot = snapshot()?;
                let s = &snapshot.value;
                let goals = open_goals(self.history.notes(s).ok().as_ref());
                let chronicle = self.history.chronicle(&self.store, s);
                let answer = self.history.read(s, |past, problem| {
                    data(s, given, past, problem, &goals, &chronicle)
                });
                wrap(&snapshot, answer)
            }
            Source::Notes => {
                self.history.observe(&self.store);
                let snapshot = snapshot()?;
                let answer = notes::notes(&snapshot.value, given, &self.history);
                wrap(&snapshot, answer)
            }
        }
    }

    fn check_plan(&self, s: &Snapshot, given: &JsonObject) -> Result<Value, String> {
        let lookup = |kind| move |name: &str| self.templates.lookup(kind, name, Some(s));
        let odds = self.odds().map_err(odds_error);
        let screen = self.store.screen().ok();
        check_plan::check_plan(
            s,
            odds.as_ref().map(|odds| &odds.value).map_err(Clone::clone),
            screen.as_ref().map(|screen| &screen.value),
            given,
            &check_plan::Rules {
                mission: &lookup(TemplateType::Mission),
                module: &lookup(TemplateType::HabModule),
            },
        )
    }

    fn plan_missions(&self, given: &JsonObject) -> Result<Value, String> {
        let snapshot = self.store.snapshot().map_err(|e| e.to_string())?;
        let s = &snapshot.value;
        let mission = |name: &str| self.templates.lookup(TemplateType::Mission, name, Some(s));
        let plan = from_odds(self, |odds| {
            missions::plan_missions(s, odds, given, &mission)
        });
        wrap(&snapshot, plan)
    }

    fn lookup_rules(&self, arguments: &Arguments) -> Result<Value, String> {
        let argument = |name| arguments.get(name);
        let look_up = |s: Option<&Snapshot>| {
            rules::lookup(&self.templates.dir, argument("query"), argument("part"), s)
        };
        let error = match self.store.snapshot() {
            Ok(snapshot) => return wrap(&snapshot, look_up(Some(&snapshot.value))),
            Err(error) => error,
        };
        let note = format!(
            "No campaign data was used, so topics that the game shows only after certain \
             research are left out: {error}"
        );
        match look_up(None) {
            Ok(data) => Ok(json!({ "note": note, "data": data })),
            Err(message) => Err(format!("{message} {note}")),
        }
    }

    fn lookup_template(&self, kind: &str, name: &str) -> Result<Value, String> {
        let kind = match kind {
            "tech" => TemplateType::Tech,
            "project" => TemplateType::Project,
            "hab_module" => TemplateType::HabModule,
            "mission" => TemplateType::Mission,
            "trait" => TemplateType::Trait,
            _ => {
                return Err(format!(
                    "`type` must be one of {}.",
                    TEMPLATE_TYPES.join(", ")
                ));
            }
        };
        let error = match self.store.snapshot() {
            Ok(snapshot) => {
                let record = self.templates.lookup(kind, name, Some(&snapshot.value));
                return wrap(&snapshot, record);
            }
            Err(error) => error,
        };
        if matches!(
            kind,
            TemplateType::Project | TemplateType::HabModule | TemplateType::Trait
        ) {
            return Err(format!(
                "A project, hab module or trait can be looked up only with campaign data, which \
                 decides what the game shows. {error}"
            ));
        }
        let note = format!("No campaign data was used: {error}");
        match self.templates.lookup(kind, name, None) {
            Ok(record) => Ok(json!({ "note": note, "data": record })),
            Err(message) => Err(format!("{message} {note}")),
        }
    }
}

/// Turns a panic in a tool into an error.
///
/// Without this, the client would wait for ever: `rmcp` 3.16 handles each request in a spawned task
/// that nobody watches (`service.rs`), so the server lives on and does not reply. The panic itself
/// is printed to stderr, and kept out of the reply because it may quote hidden values.
fn guard(answer: impl FnOnce() -> Result<Value, String>) -> Result<Value, String> {
    // Calls share only the history and `numbers`, which no answer leaves half changed.
    panic::catch_unwind(AssertUnwindSafe(answer)).unwrap_or_else(|_| {
        Err("The server failed to answer. This is a bug; its log has the details.".to_string())
    })
}

fn tool(spec: &Spec) -> Tool {
    let mut schema = match spec.source {
        Source::Forecast => forecast::schema(),
        Source::Query => query::input_schema(),
        Source::Missions => missions::schema(),
        Source::History(schema, _) => schema(),
        Source::Notes => notes::schema(),
        Source::Planning(schema, _) => schema(),
        Source::Campaign(_) | Source::Template | Source::Rules => string_arguments(spec),
    };
    drop_the_obvious(&mut schema);
    let annotations = match spec.source {
        // It can delete a note. Nothing outside the server's folder changes.
        Source::Notes => ToolAnnotations::new()
            .read_only(false)
            .destructive(true)
            .open_world(false),
        Source::Campaign(_)
        | Source::Planning(..)
        | Source::Template
        | Source::Rules
        | Source::Missions
        | Source::Forecast
        | Source::Query
        | Source::History(..) => ToolAnnotations::new().read_only(true),
    };
    Tool::new(spec.name, spec.description, schema).with_annotations(annotations)
}

/// Removes from a schema what a model does not need, because the whole list goes to the model with
/// each request. The schema does not have to forbid unknown arguments: every tool refuses them
/// itself.
fn drop_the_obvious(schema: &mut JsonObject) {
    fn inside(value: &mut Value) {
        match value {
            Value::Object(fields) => drop_the_obvious(fields),
            Value::Array(items) => items.iter_mut().for_each(inside),
            _ => {}
        }
    }
    schema.retain(|name, value| match name.as_str() {
        "additionalProperties" => *value != json!(false),
        "required" => *value != json!([]),
        _ => true,
    });
    schema.values_mut().for_each(inside);
}

/// Returns the schema of a tool whose arguments are all strings, or lists of them.
fn string_arguments(spec: &Spec) -> JsonObject {
    let properties: JsonObject = spec
        .arguments
        .iter()
        .map(|argument| {
            let mut property = json!({
                "type": "string",
                "description": argument.description,
            });
            if argument.list {
                property["type"] = json!("array");
                property["items"] = json!({ "type": "string", "enum": argument.choices });
            } else if !argument.choices.is_empty() {
                property["enum"] = json!(argument.choices);
            }
            (argument.name.to_string(), property)
        })
        .collect();
    let required: Vec<&str> = spec
        .arguments
        .iter()
        .filter(|a| a.required)
        .map(|a| a.name)
        .collect();
    [
        ("type", json!("object")),
        ("properties", properties.into()),
        ("required", json!(required)),
        ("additionalProperties", json!(false)),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect()
}

impl ServerHandler for Advisor {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "terra-invicta-advisor",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            TOOLS.iter().map(tool).collect(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let given = request.arguments.unwrap_or_default();
        let result = match guard(|| self.answer(&request.name, &given)) {
            Ok(answer) => CallToolResult::structured(answer),
            Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
        };
        Ok(result.into())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rmcp::ServiceExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::*;

    /// Claude Code cuts longer texts without saying so.
    #[test]
    fn nothing_the_client_shows_the_agent_is_cut() {
        let length = INSTRUCTIONS.chars().count();
        assert!(length <= 3950, "the instructions have {length} characters");
        let own = length - include_str!("primer-short.md").chars().count();
        assert!(own <= 1700, "{own} characters leave too few for the rules");
        for spec in &TOOLS {
            let length = spec.description.chars().count();
            assert!(length < 2000, "{} has {length} characters", spec.name);
        }
    }

    #[test]
    fn a_panicking_tool_is_a_tool_error_that_does_not_quote_the_panic() {
        let error = guard(|| panic!("sentinel")).expect_err("it panicked");

        assert!(error.contains("bug"), "{error}");
        assert!(!error.contains("sentinel"), "quotes the panic: {error}");
    }

    /// Goes through `rmcp`, because it is `rmcp` that would send no reply.
    #[tokio::test]
    async fn a_call_that_panics_is_still_answered() {
        let advisor = Advisor::new(
            Store {
                data_dir: "unused".into(),
            },
            Templates {
                dir: "unused".into(),
            },
            Arc::new(History::new(None, &[])),
        );
        let (client, server) = tokio::io::duplex(1 << 16);
        let server = tokio::spawn(async move {
            advisor
                .serve(server)
                .await?
                .waiting()
                .await
                .map_err(Box::<dyn std::error::Error + Send + Sync>::from)
        });
        let (read, mut write) = tokio::io::split(client);
        let mut replies = BufReader::new(read).lines();
        for message in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"},
            }}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": PANICKING_TOOL}}),
        ] {
            let line = format!("{message}\n");
            write.write_all(line.as_bytes()).await.expect("sent");
        }

        let mut reply = Value::Null;
        while reply["id"] != 2 {
            let line = tokio::time::timeout(Duration::from_secs(10), replies.next_line())
                .await
                .expect("the panicking call got no reply")
                .expect("readable")
                .expect("the server is still running");
            reply = serde_json::from_str(&line).expect("a JSON reply");
        }

        assert_eq!(reply["result"]["isError"], true, "{reply}");
        server.abort();
    }
}
