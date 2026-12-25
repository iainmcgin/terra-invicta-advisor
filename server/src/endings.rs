//! How each mission of a planning phase ended, from the game's own lines.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;

use crate::contract::Snapshot;
use crate::history::book::{Chronicle, MISSION, Phase, Told};
use crate::history::own::{CONTACT, Mission, faction_of};
use crate::ledger::{self, Price, Spent};

/// What a line says came of a mission: "Critical Success", or "completed" for one that cannot
/// fail. `None`: it is not the result of a mission.
pub(crate) fn outcome_in(text: &str) -> Option<&str> {
    if let Some((_, rest)) = text.split_once(" rolled a ") {
        let (outcome, rest) = rest.split_once(" for ")?;
        return rest.contains(" mission").then_some(outcome);
    }
    let (_, rest) = text.split_once(" completed ")?;
    rest.contains(" mission").then_some("completed")
}

/// "Success Chance: 66%", in percent.
pub(crate) fn chance_in(report: &str) -> Option<&str> {
    let (_, rest) = report.split_once("Success Chance")?;
    let rest = rest.trim_start_matches([':', ' ']);
    let (percent, _) = rest.split_once('%')?;
    let is_number = |c: char| c.is_ascii_digit() || c == '.';
    (!percent.is_empty() && percent.chars().all(is_number)).then_some(percent)
}

/// "Target: X."
pub(crate) fn target_in(report: &str) -> Option<&str> {
    let (_, rest) = report.split_once("Target")?;
    let rest = rest.trim_start_matches([':', ' ']);
    let end = rest.find(". ").unwrap_or(rest.len());
    let name = rest[..end].trim_end_matches('.');
    (!name.is_empty() && name.chars().count() <= 80).then_some(name)
}

/// A line of the game's log on a mission as "2028-01-06 Bo Lind: Advise, Germany: completed".
/// `None`: the line is of another form.
fn in_short(told: &Told) -> Option<String> {
    let line = told.line();
    let name = doer(told)?;
    let rest = line.strip_prefix(name)?;
    let rest = [" for the ", " completed their "]
        .iter()
        .find_map(|before| rest.split_once(before))?
        .1;
    let (mission, place) = rest.split_once(" mission")?;
    let place = place.trim().trim_end_matches('.');
    let place = ["in the ", "in ", "targeting "]
        .iter()
        .find_map(|before| place.strip_prefix(before))
        .unwrap_or(place);
    let place = place
        .split_once(" region of ")
        .map_or(place, |(_, nation)| nation);
    let place = match place {
        "" => String::new(),
        place => format!(", {place}"),
    };
    let outcome = outcome_in(line)?;
    Some(format!("{} {name}: {mission}{place}: {outcome}", told.date))
}

pub(crate) fn shortened(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let start: String = text.chars().take(most).collect();
    // Not in the middle of a word.
    let end = start.rfind(' ').filter(|end| *end > most / 2);
    format!("{}…", &start[..end.unwrap_or(start.len())])
}

/// One mission of a phase.
#[derive(Debug)]
pub(crate) struct Ending<'a> {
    /// `None`: only its result is known.
    pub planned: Option<&'a Mission>,
    pub result: Option<&'a Told>,
    /// What it cost by the faction's ledger, if nothing else can have cost it.
    pub paid: Option<String>,
    /// For a Contact mission that is over: what is known of its trade.
    pub trade: Option<String>,
}

impl Ending<'_> {
    /// Such as "Amara Okafor: Control Nation, Germany, 62% for 8 Influence".
    pub fn plan(&self) -> Option<String> {
        let mission = self.planned?;
        let mut text = format!("{}: {}", mission.councilor, mission.mission);
        let report = self.result.and_then(|told| told.report.as_deref());
        let target = report.and_then(target_in);
        if let Some(target) = mission.target.as_deref().or(target) {
            text.push_str(&format!(", {target}"));
        }
        let price = self.price();
        if !price.is_empty() {
            text.push_str(&format!(", {price}"));
        }
        Some(text)
    }

    /// Chance and spend, as far as they are known.
    pub fn price(&self) -> String {
        let report = self.result.and_then(|told| told.report.as_deref());
        let planned = self.planned.and_then(|m| m.chance);
        let from_ledger = self
            .paid
            .as_ref()
            .map(|paid| format!("{paid} by the ledger"));
        let chance = match (report.and_then(chance_in), planned) {
            // As it was when the mission was done.
            (Some(percent), _) => Some(format!("{percent}%")),
            (None, Some(chance)) => Some(format!("{:.0}%", chance * 100.0)),
            (None, None) => None,
        };
        let spend = self.planned.and_then(|m| {
            let resource = m.resource.as_deref()?;
            let seen = if m.last_seen { " (last seen)" } else { "" };
            Some(format!(
                "{} {resource}{seen}",
                crate::query::rounded(m.spend?)
            ))
        });
        match (chance, from_ledger.or(spend)) {
            (Some(chance), Some(spend)) => format!("{chance} for {spend}"),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => String::new(),
        }
    }

    /// In one line. `running`: the phase is the last one, so a result can still come.
    pub fn text(&self, running: bool) -> String {
        let on = self.result.filter(|_| self.planned.is_some());
        let on = on.map(|told| format!(" on {}", told.date));
        let trade = self.trade.as_ref().map(|trade| format!("; {trade}"));
        self.short(running) + &on.unwrap_or_default() + &trade.unwrap_or_default()
    }

    fn outcome(&self, running: bool) -> &str {
        match self.result {
            Some(told) => outcome_in(&told.text).unwrap_or("ended"),
            None if running => "no result yet",
            None => "no result in the log",
        }
    }

    /// At most about `most` characters, and whether that cut it. The outcome is always whole.
    /// The trade of a Contact mission has as much room again.
    pub fn within(&self, most: usize, running: bool) -> (String, bool) {
        let (mut line, mut is_cut) = self.without_trade(most, running);
        if let Some(trade) = &self.trade {
            let short = shortened(trade, most);
            is_cut |= short != *trade;
            line.push_str(&format!("; {short}"));
        }
        (line, is_cut)
    }

    fn without_trade(&self, most: usize, running: bool) -> (String, bool) {
        let whole = match (self.planned, self.result) {
            (None, Some(told)) => in_short(told).unwrap_or_else(|| self.short(running)),
            _ => self.short(running),
        };
        if whole.chars().count() <= most {
            return (whole, false);
        }
        let outcome = self.outcome(running);
        let about = match (self.plan(), self.result) {
            (Some(plan), _) => plan,
            (None, Some(_)) => {
                let about = whole.strip_suffix(outcome).unwrap_or(&whole);
                about.trim_end_matches([':', ' ']).to_string()
            }
            (None, None) => return (whole, false),
        };
        let room = most.saturating_sub(outcome.chars().count() + 2).max(20);
        (format!("{}: {outcome}", shortened(&about, room)), true)
    }

    /// `text` without the date of the result and the trade.
    pub fn short(&self, running: bool) -> String {
        let ending = self.outcome(running).to_string();
        match (self.plan(), self.result) {
            (Some(plan), _) => format!("{plan}: {ending}"),
            (None, Some(told)) => {
                let price = self.price();
                let price = if price.is_empty() {
                    price
                } else {
                    format!(" ({price})")
                };
                format!("{} {}{price}", told.date, told.line())
            }
            (None, None) => ending,
        }
    }
}

/// A phase that is over, with what is known of its missions.
pub(crate) struct Over<'a> {
    pub date: NaiveDate,
    /// Whether the missions were recorded when it ended.
    pub recorded: bool,
    /// No phase began after it.
    pub running: bool,
    pub endings: Vec<Ending<'a>>,
    /// What the missions cost together, where it is not known which of them cost it.
    pub paid: Option<String>,
}

/// Who did the mission whose result this line is.
fn doer(told: &Told) -> Option<&str> {
    let line = told.line();
    outcome_in(line).filter(|_| told.kind == MISSION)?;
    let (name, _) = line
        .split_once(" rolled a ")
        .or_else(|| line.split_once(" completed "))?;
    Some(name)
}

/// The result of each mission that was planned. Each line ends one mission at most.
pub(crate) struct Results<'a> {
    chronicle: &'a Chronicle,
    /// Oldest first.
    all: Vec<(&'a str, &'a Told)>,
    /// By the day of the phase and the place of the mission in it.
    of_planned: HashMap<(NaiveDate, usize), &'a Told>,
    taken: HashSet<*const Told>,
}

impl<'a> Results<'a> {
    pub fn of(chronicle: &'a Chronicle) -> Self {
        let lines = chronicle.entries.iter().rev();
        let mut results = Self {
            chronicle,
            all: lines.filter_map(|told| Some((doer(told)?, told))).collect(),
            of_planned: HashMap::new(),
            taken: HashSet::new(),
        };
        // The newest phase first. A result of the day on which a phase began is its own if it
        // planned that mission and has no later result. Else it is left for the phase before.
        for phase in chronicle.phases.iter().rev() {
            let next = results.next(phase.date);
            for (i, planned) in phase.missions.iter().enumerate() {
                let mission = format!("{} mission", planned.mission);
                let theirs = results.all.iter().filter(|(name, told)| {
                    *name == planned.councilor
                        && told.text.contains(&mission)
                        && told.date >= phase.date
                        && next.is_none_or(|next| told.date <= next)
                        && !results.taken.contains(&std::ptr::from_ref(*told))
                });
                let theirs: Vec<&Told> = theirs.map(|(_, told)| *told).collect();
                let within = |told: &&&Told| told.date > phase.date && Some(told.date) != next;
                let first_day = theirs.iter().rev().find(|told| told.date == phase.date);
                let found = theirs.iter().find(within).or(first_day).or(theirs.first());
                if let Some(told) = found {
                    results.taken.insert(std::ptr::from_ref(*told));
                    results.of_planned.insert((phase.date, i), told);
                }
            }
        }
        results
    }

    /// What is known of the trade of the mission that this line ended, if it was a Contact.
    pub fn trade(&self, s: &Snapshot, result: &Told) -> Option<String> {
        let is_contact = |told: &Told| told.text.contains(&format!("{CONTACT} mission"));
        if !is_contact(result) || doer(result).is_none() {
            return None;
        }
        let on_the_day = |told: &&Told| told.date == result.date;
        let ended = self.all.iter().map(|(_, told)| *told).filter(on_the_day);
        let others = ended.filter(|told| is_contact(told) && !std::ptr::eq(*told, result));
        let others: Vec<Option<String>> = others.map(|told| self.faction(s, told)).collect();
        let entries = self.chronicle.entries.iter().filter(on_the_day);
        let trades: Vec<&ledger::Trade> = entries.filter_map(|told| told.trade.as_ref()).collect();
        let faction = self.faction(s, result);
        Some(ledger::contact(
            &trades,
            &self.chronicle.payments,
            result.date,
            faction.as_deref(),
            &others,
        ))
    }

    /// The faction of the target of the Contact mission that this line ended.
    fn faction(&self, s: &Snapshot, result: &Told) -> Option<String> {
        let mut planned = self.of_planned.iter();
        let planned = planned.find(|(_, told)| std::ptr::eq(**told, result));
        let planned = planned.and_then(|((date, i), _)| {
            let mut phases = self.chronicle.phases.iter();
            phases.find(|phase| phase.date == *date)?.missions.get(*i)
        });
        if let Some(faction) = planned.and_then(|mission| mission.faction.clone()) {
            return Some(faction);
        }
        let target = planned.and_then(|mission| mission.target.as_deref());
        let target = target.or_else(|| target_in(result.report.as_deref()?))?;
        faction_of(s, target)
    }

    fn next(&self, date: NaiveDate) -> Option<NaiveDate> {
        let mut days = self.chronicle.phase_days.iter();
        days.find(|day| **day > date).copied()
    }

    /// The phase that began on `date`.
    pub fn of_phase(&self, s: &Snapshot, date: NaiveDate) -> Over<'a> {
        let next = self.next(date);
        let mut phases = self.chronicle.phases.iter();
        let phase: Option<&Phase> = phases.find(|phase| phase.date == date);
        let planned = phase.iter().flat_map(|phase| &phase.missions).enumerate();
        let mut endings: Vec<Ending> = planned
            .map(|(i, planned)| Ending {
                planned: Some(planned),
                result: self.of_planned.get(&(date, i)).copied(),
                paid: None,
                trade: None,
            })
            .collect();
        self.add_unplanned(s, date, &mut endings);
        for ending in &mut endings {
            ending.trade = ending.result.and_then(|told| self.trade(s, told));
        }
        let paid = self.share_costs(date, phase, &mut endings);
        Over {
            date,
            recorded: phase.is_some(),
            running: next.is_none(),
            endings,
            paid,
        }
    }

    /// Adds the results of councilors without a planned mission. Such a mission was over before
    /// anybody looked, or its phase has no record.
    fn add_unplanned(&self, s: &Snapshot, date: NaiveDate, endings: &mut Vec<Ending<'a>>) {
        let next = self.next(date);
        // A result of the day on which a phase begins can belong to the phase before.
        let nearness = |told: &Told| match told.date {
            day if day == date => 1,
            day if Some(day) == next => 2,
            _ => 0,
        };
        let team = s.councilors.iter().filter(|c| c.is_mine);
        for councilor in team.map(|c| c.name.as_str()) {
            let is_planned = |e: &Ending| e.planned.is_some_and(|m| m.councilor == councilor);
            if endings.iter().any(is_planned) {
                continue;
            }
            let theirs = self.all.iter().filter(|(name, told)| {
                *name == councilor
                    && told.date >= date
                    && next.is_none_or(|next| told.date <= next)
                    && !self.taken.contains(&std::ptr::from_ref(*told))
            });
            if let Some((_, told)) = theirs.min_by_key(|(_, told)| (nearness(told), told.date)) {
                endings.push(Ending {
                    planned: None,
                    result: Some(told),
                    paid: None,
                    trade: None,
                });
            }
        }
    }

    /// Gives each mission what it cost, where the payments show it. Returns what they cost
    /// together where they do not.
    fn share_costs(
        &self,
        date: NaiveDate,
        phase: Option<&Phase>,
        endings: &mut [Ending<'a>],
    ) -> Option<String> {
        let price = |ending: &Ending<'a>| {
            let planned = ending.planned;
            Price {
                spend: planned.filter(|m| !m.last_seen).and_then(|m| m.spend),
                resource: planned.and_then(|m| m.resource.as_deref()),
            }
        };
        // Without a record there can be missions that nobody knows of.
        let prices: Vec<Price> = match phase {
            Some(_) => endings.iter().map(price).collect(),
            None => Vec::new(),
        };
        let confirmed = phase.is_some_and(|phase| phase.confirmed);
        match ledger::spent(&self.chronicle.payments, date, &prices, confirmed) {
            Spent::Nothing => None,
            Spent::By(i, price) => {
                endings[i].paid = Some(price);
                None
            }
            Spent::Together(text) => Some(text),
        }
    }
}

/// The last phase that is over: not the one that is open now.
pub(crate) fn last_phase<'a>(chronicle: &'a Chronicle, s: &Snapshot) -> Option<Over<'a>> {
    let mut days = chronicle
        .phase_days
        .iter()
        .rev()
        .filter(|day| **day <= s.game_date);
    let mut date = days.next()?;
    if s.mission_phase_active {
        date = days.next()?;
    }
    Some(Results::of(chronicle).of_phase(s, *date))
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::history::History;
    use crate::history::tests::World;

    fn result(date: &str, text: &str) -> Value {
        let day = date[8..].trim_start_matches('0');
        json!({"date": date, "text": format!("{day} March 2027: {text}"), "outcome": "Success"})
    }

    /// Amara and Bo got a mission in the phase of 16 March, at this spend. Amara's is over.
    pub(crate) fn after_a_phase(spend: f64) -> (World, History) {
        seen_in_the_phase(spend, "confirmed")
    }

    pub(crate) fn seen_in_the_phase(spend: f64, state: &str) -> (World, History) {
        with_prices(json!(spend), ("Japan", 5.0), state)
    }

    /// `on_screen`: the target and price that the screen has for Bo. In the snapshot it is South Korea.
    pub(crate) fn with_prices(
        amara: Value,
        on_screen: (&str, f64),
        state: &str,
    ) -> (World, History) {
        let mut world = World::new();
        let own = world.snapshot["councilors"][0].clone();
        let mut bo = own.clone();
        (bo["id"], bo["name"]) = (json!(6101), json!("Bo Lind"));
        world.snapshot["councilors"]
            .as_array_mut()
            .unwrap()
            .push(bo);
        let assign = |world: &mut World, missions: [Option<(&str, &str)>; 2]| {
            let mine = world.snapshot["councilors"].as_array_mut().unwrap();
            let mine = mine.iter_mut().filter(|c| c["is_mine"] == true);
            for (councilor, mission) in mine.zip(missions) {
                councilor["current_mission"] = json!(mission.map(|(name, _)| name));
                councilor["mission_target"] = json!(mission.map(|(_, target)| target));
            }
        };
        world.snapshot["events"] = json!([]);
        world.snapshot["mission_log"] = json!([]);
        assign(&mut world, [None, None]);
        let history = world.history();
        world.on(&history, "2027-03-10");
        world.snapshot["mission_phase_active"] = json!(true);
        let mission = |id: i64, name: &str, mission: [&str; 2], target: &str, spend: Value| {
            json!({"councilor": {"id": id, "name": name}, "mission": mission[0], "mission_name": mission[1],
                "target": {"kind": "nation", "id": 1, "name": target, "data_name": null, "nation": null},
                "resource": "Influence", "spend": spend})
        };
        let screen = include_str!("../../contract/samples/screen.json");
        let mut screen: Value = serde_json::from_str(screen).unwrap();
        screen["session"] = world.snapshot["session"].clone();
        screen["game_date"] = json!("2027-03-16");
        screen["mission_phase"] = json!(state);
        screen["assigned_missions"] = json!([
            mission(
                6001,
                "Amara Okafor",
                ["GainInfluence", "Control Nation"],
                "North Korea",
                amara
            ),
            mission(
                6101,
                "Bo Lind",
                ["Advise", "Advise"],
                on_screen.0,
                json!(on_screen.1)
            ),
        ]);
        world.put("screen.dat", &screen);
        let odds = include_str!("../../contract/samples/odds.json");
        let mut odds: Value = serde_json::from_str(odds).unwrap();
        odds["session"] = world.snapshot["session"].clone();
        odds["game_date"] = json!("2027-03-16");
        world.put("odds.dat", &odds);
        world.on(&history, "2027-03-16");
        // Bo's mission was changed in the last moment, and Amara's is over at once.
        world.snapshot["mission_phase_active"] = json!(false);
        assign(&mut world, [None, Some(("Advise", "South Korea"))]);
        world.snapshot["mission_log"] = json!([result(
            "2027-03-17",
            "Amara Okafor rolled a Critical Success for the Control Nation mission in Seoul, South Korea."
        ),]);
        world.on(&history, "2027-03-17");
        (world, history)
    }

    fn told(world: &World, history: &History) -> Vec<String> {
        let s = world.typed();
        let chronicle = history.chronicle(&world.store(), &s);
        let phase = last_phase(&chronicle, &s).expect("a phase");
        phase
            .endings
            .iter()
            .map(|e| e.text(phase.running))
            .collect()
    }

    #[test]
    fn each_mission_has_its_price_its_chance_and_its_end() {
        let (mut world, history) = after_a_phase(8.0);
        assert_eq!(
            told(&world, &history),
            [
                "Amara Okafor: Control Nation, North Korea, 32% for 8 Influence: Critical Success on 2027-03-17",
                "Bo Lind: Advise, South Korea: no result yet",
            ]
        );
        // The next phase, whose result comes on its first day, and a report that came late.
        let log = world.snapshot["mission_log"].as_array_mut().unwrap();
        log[0]["report"] = json!("Target: Pyongyang. Success Chance: 44%. Roll: 1%.");
        log.insert(
            0,
            result(
                "2027-04-01",
                "Bo Lind completed their Advise mission in Berlin.",
            ),
        );
        log.insert(
            0,
            json!({"date": "2027-04-01", "text": "1 April 2027: Assign Councilors to missions." }),
        );
        world.snapshot["mission_phase_active"] = json!(true);
        world.on(&history, "2027-04-01");
        assert_eq!(
            told(&world, &history),
            [
                "Amara Okafor: Control Nation, North Korea, 44% for 8 Influence: Critical Success on 2027-03-17",
                "Bo Lind: Advise, South Korea: completed on 2027-04-01",
            ]
        );
    }

    /// What was on screen is not known to be in the snapshot, so a spend that no odds have has
    /// no chance.
    #[test]
    fn a_chance_is_told_only_for_the_very_spend() {
        let (world, history) = after_a_phase(5.0);
        let first = &told(&world, &history)[0];
        assert!(first.contains("North Korea, 5 Influence:"), "{first}");
    }

    #[test]
    fn without_a_record_of_the_phase_its_results_are_told() {
        let mut world = World::new();
        world.snapshot["events"] = json!([]);
        world.snapshot["mission_log"] = json!([
            {"date": "2027-03-17", "text": "17 March 2027: Amara Okafor completed their Advise mission in Seoul.", "outcome": "Success"},
            {"date": "2027-03-16", "text": "16 March 2027: Assign Councilors to missions." },
            {"date": "2027-03-02", "text": "2 March 2027: Amara Okafor completed their Purge mission in Oslo.", "outcome": "Success"},
        ]);
        world.snapshot["councilors"][0]["current_mission"] = Value::Null;
        world.snapshot["councilors"][0]["mission_target"] = Value::Null;
        let history = History::new(None, &[]);
        world.on(&history, "2027-03-20");
        assert_eq!(
            told(&world, &history),
            ["2027-03-17 Amara Okafor completed their Advise mission in Seoul."]
        );
    }

    #[test]
    fn a_report_tells_target_and_chance_in_both_forms() {
        let real = "Target: Germany. We gain. Success Chance: 66%. Roll: 60%.";
        assert_eq!(
            (target_in(real), chance_in(real)),
            (Some("Germany"), Some("66"))
        );
        let sample = "Opinion rises. Target South Korea. Success Chance 63%. Roll 12.";
        assert_eq!(
            (target_in(sample), chance_in(sample)),
            (Some("South Korea"), Some("63"))
        );
        assert_eq!((target_in("Nothing."), chance_in("Nothing.")), (None, None));
        assert_eq!(
            outcome_in("Bo rolled a Failure for the Coup mission in Oslo."),
            Some("Failure")
        );
        assert_eq!(
            outcome_in("We have completed the Research Alien Methods objective."),
            None
        );
    }

    fn log(world: &mut World, date: &str, text: &str) {
        let log = world.snapshot["mission_log"].as_array_mut().unwrap();
        log.insert(0, result(date, text));
    }

    /// Of the phase of 16 March and that of 1 April, in which Bo advises again.
    fn two_phases_with_the_same_mission() -> (World, History) {
        let (mut world, history) = after_a_phase(8.0);
        world.snapshot["mission_phase_active"] = json!(true);
        world.on(&history, "2027-04-01");
        world.snapshot["mission_phase_active"] = json!(false);
        (world, history)
    }

    fn of(world: &World, history: &History, date: &str) -> Vec<String> {
        let s = world.typed();
        let chronicle = history.chronicle(&world.store(), &s);
        let phase = Results::of(&chronicle).of_phase(&s, date.parse().unwrap());
        let lines = phase.endings.iter().map(|e| e.text(phase.running));
        lines.filter(|line| line.contains("Bo Lind")).collect()
    }

    #[test]
    fn a_result_ends_one_phase_only() {
        let (mut world, history) = two_phases_with_the_same_mission();
        let advise = "Bo Lind completed their Advise mission in Berlin.";
        log(&mut world, "2027-04-01", advise);
        world.on(&history, "2027-04-02");
        assert_eq!(
            [
                of(&world, &history, "2027-03-16"),
                of(&world, &history, "2027-04-01")
            ]
            .concat(),
            [
                "Bo Lind: Advise, South Korea: no result in the log",
                "Bo Lind: Advise, South Korea: completed on 2027-04-01",
            ]
        );
        // The later one is that of the new phase, so the first is left for the old.
        log(&mut world, "2027-04-03", advise);
        world.on(&history, "2027-04-04");
        assert_eq!(
            [
                of(&world, &history, "2027-03-16"),
                of(&world, &history, "2027-04-01")
            ]
            .concat(),
            [
                "Bo Lind: Advise, South Korea: completed on 2027-04-01",
                "Bo Lind: Advise, South Korea: completed on 2027-04-03",
            ]
        );
    }

    #[test]
    fn a_line_on_a_councilor_is_not_their_result() {
        let (mut world, history) = after_a_phase(8.0);
        log(
            &mut world,
            "2027-03-18",
            "Eve Rival rolled a Success for the Advise mission targeting Bo Lind.",
        );
        world.on(&history, "2027-03-19");
        assert_eq!(
            of(&world, &history, "2027-03-16"),
            ["Bo Lind: Advise, South Korea: no result yet"]
        );
        world.snapshot["councilors"][1]["current_mission"] = Value::Null;
        let history = History::new(None, &[]);
        world.snapshot["mission_log"].as_array_mut().unwrap().push(
            json!({"date": "2027-03-16", "text": "16 March 2027: Assign Councilors to missions." }),
        );
        world.on(&history, "2027-03-20");
        assert_eq!(of(&world, &history, "2027-03-16"), Vec::<String>::new());
    }

    /// The screen of the last phase says nothing about this one.
    #[test]
    fn a_councilor_without_a_mission_gets_no_old_plan() {
        let (mut world, history) = after_a_phase(8.0);
        world.snapshot["mission_phase_active"] = json!(true);
        world.on(&history, "2027-04-01");
        world.snapshot["mission_phase_active"] = json!(false);
        for councilor in world.snapshot["councilors"].as_array_mut().unwrap() {
            councilor["current_mission"] = Value::Null;
            councilor["mission_target"] = Value::Null;
        }
        world.on(&history, "2027-04-02");
        assert_eq!(told(&world, &history), Vec::<String>::new());
    }

    #[test]
    fn a_plan_of_an_abandoned_future_is_only_a_hint_of_the_price() {
        let (mut world, history) = after_a_phase(8.0);
        world.load_a_save("second");
        // Before the missions were given, and then nobody gets one.
        world.snapshot["mission_phase_active"] = json!(false);
        for councilor in world.snapshot["councilors"].as_array_mut().unwrap() {
            councilor["current_mission"] = Value::Null;
            councilor["mission_target"] = Value::Null;
        }
        world.snapshot["mission_log"] = json!([
            {"date": "2027-03-16", "text": "16 March 2027: Assign Councilors to missions." }]);
        for history in [&history, &world.history()] {
            world.on(history, "2027-03-16");
            assert_eq!(told(&world, history), Vec::<String>::new());
        }
    }

    /// The spend can be changed until the phase ends.
    #[test]
    fn a_spend_is_only_the_last_seen_until_the_player_confirmed() {
        let (world, history) = after_a_phase(8.0);
        assert!(!told(&world, &history)[0].contains("last seen"));
        let (world, history) = seen_in_the_phase(8.0, "assigning");
        let first = &told(&world, &history)[0];
        assert!(
            first.contains("32% for 8 Influence (last seen): Critical"),
            "{first}"
        );
    }

    #[test]
    fn a_result_without_a_plan_is_short_and_keeps_mission_and_outcome() {
        let (mut world, _) = after_a_phase(8.0);
        for councilor in world.snapshot["councilors"].as_array_mut().unwrap() {
            councilor["current_mission"] = Value::Null;
            councilor["mission_target"] = Value::Null;
        }
        world.snapshot["mission_log"] = json!([
            result("2027-03-18", "Bo Lind rolled a Success for the Public Campaign mission in the Berlin region of Germany."),
            {"date": "2027-03-16", "text": "16 March 2027: Assign Councilors to missions." }]);
        let history = History::new(None, &[]);
        world.on(&history, "2027-03-20");
        let s = world.typed();
        let chronicle = history.chronicle(&world.store(), &s);
        let phase = last_phase(&chronicle, &s).unwrap();
        let ending = |most| phase.endings[0].within(most, true);
        let whole = "2027-03-18 Bo Lind: Public Campaign, Germany: Success";
        assert_eq!(ending(110), (whole.to_string(), false));
        let (cut, is_cut) = ending(50);
        assert!(
            is_cut && cut.contains("Public Campaign") && cut.ends_with("…: Success"),
            "{cut}"
        );
    }
}
