//! Planets, moons and asteroids: surveys, sites and what the player can do there.

use serde_json::{Value, json};

use crate::contract::{HabSite, Launch, Snapshot, SpaceBody, SpaceBodySurvey};
use crate::mod_version;
use crate::names::{Match, find, fold};
use crate::orgs::compact;

/// The most rows of an answer. Late in a campaign the player can reach hundreds of bodies.
const MOST_ROWS: usize = 40;

const FREE: &str = "`free` at a site: nobody has a base there, planned or built. False without `base`: \
    a base stands there, and you know nothing else about it. In `unknown`: your survey is not finished.";

/// The note for a file without `free`, which an older mod wrote.
const NO_BASE: &str = "A site without `base` has none that your faction knows of. There can still be a hidden \
    one, so do not call it free: the game decides at its list of targets.";

const AT_SITES: &str = "`outpost` at a site is the price of a first base there. Without it: taken, not known, \
    or not surveyed.";

/// Returns whether the site is free, or `None` if that is not known.
pub(crate) fn is_free(site: &HabSite) -> Option<bool> {
    site.free.or(site.base.is_some().then_some(false))
}

/// Returns what the file does not tell of a site, beside its `unknown`. A null base means only that
/// the player knows of none: whether there is one is known only of a free site.
pub(crate) fn not_known(site: &HabSite) -> &'static [&'static str] {
    match is_free(site) {
        Some(true) => &[],
        _ if site.base.is_some() => &[],
        Some(false) => &["base", "base_owner"],
        None => &["base", "base_owner", "free"],
    }
}

/// Returns the note on the sites. In the file of an older mod, those of a surveyed body do not say
/// whether they are free.
fn about_sites(bodies: &[SpaceBody]) -> &'static str {
    let surveyed = bodies.iter().filter(|body| rank(body) == 0);
    let mut sites = surveyed.flat_map(|body| &body.sites);
    match sites.any(|site| is_free(site).is_none()) {
        true => NO_BASE,
        false => FREE,
    }
}

/// The mod leaves `days` out while the stored mission control is stale, because the game's own
/// check would refresh it: `HasMissionControlFor` in CollectLaunches.cs.
const LAUNCHES: &str = "From Earth, to the site or orbit that needs the least Boost: only the core of a \
    first base (outpost) or first station (platform). `days` includes building. Without `days` you cannot pay for it \
    now or, for a base or station, have too little free mission control, or the game's total was not up to date: \
    compare use and capacity in `get_resources`. `mine_boost`: for a first mine, also before you can build one.";

const SURVEY_FIRST: &str = "A first base (outpost) needs your own finished survey of the body. \
    Until then the game gives no price for one, so none is here.";

/// Returns the bodies that the player can act on, or one body with its sites and what orbits it.
pub fn get_space_bodies(s: &Snapshot, body: Option<&str>) -> Result<Value, String> {
    let bodies = s.space_bodies.as_ref().ok_or_else(|| {
        // A refusal carries no `mod_warning`.
        let why = mod_version::warning(s).unwrap_or_default();
        format!("{} {why}", mod_version::section_not_known(s))
            .trim()
            .to_string()
    })?;
    match body {
        Some(query) => one(s, bodies, query),
        None => Ok(all(bodies)),
    }
}

fn all(bodies: &[SpaceBody]) -> Value {
    let mut listed: Vec<&SpaceBody> = bodies.iter().filter(|b| is_of_use(b)).collect();
    // Surveyed first, then under way, then possible, each with the least Boost first.
    listed.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then(least_boost(a).total_cmp(&least_boost(b)))
    });
    let rows: Vec<Value> = listed.iter().take(MOST_ROWS).map(|b| row(b)).collect();
    let mut answer = json!({
        "bodies": rows,
        "note": about_sites(bodies),
        "launches": LAUNCHES,
        "bases": SURVEY_FIRST,
        "others": "Bodies where you can do nothing now are not listed. Ask for one by name.",
    });
    if listed.len() > MOST_ROWS {
        let names: Vec<&str> = listed[MOST_ROWS..]
            .iter()
            .map(|b| b.name.as_str())
            .collect();
        answer["also_of_use"] = json!(names);
    }
    answer
}

fn rank(body: &SpaceBody) -> u8 {
    match body.survey {
        SpaceBodySurvey::Done => 0,
        SpaceBodySurvey::ProbeOnItsWay | SpaceBodySurvey::FleetSurveying => 1,
        SpaceBodySurvey::None => 2,
    }
}

fn least_boost(body: &SpaceBody) -> f64 {
    let launches = body.launches.iter().flatten();
    let boost = launches.map(|l| l.cost.get("Boost").copied().unwrap_or(0.0));
    boost.fold(f64::INFINITY, f64::min)
}

/// Returns the launches by kind: the cost, the days until it is done, and the place it is for.
fn launches(launches: &[Launch]) -> Value {
    let by_kind = launches.iter().map(|launch| {
        let mut answer = json!(launch.cost);
        if let Some(days) = launch.days {
            answer["days"] = json!(days);
        }
        if let Some(to) = &launch.to {
            answer["to"] = json!(to);
        }
        (launch.kind.to_string(), answer)
    });
    Value::Object(by_kind.collect())
}

fn is_of_use(body: &SpaceBody) -> bool {
    body.survey != SpaceBodySurvey::None
        || body.can_send_probe != Some(false)
        || body.launches.as_ref().is_some_and(|l| !l.is_empty())
        || body.sites.iter().any(|site| is_free(site) == Some(false))
}

/// Returns the name of a body in the game, which calls the Moon only Luna.
pub(crate) fn name_in_game(query: &str) -> &str {
    match fold(query.trim()).as_str() {
        "moon" | "the moon" => "Luna",
        _ => query,
    }
}

fn one(s: &Snapshot, bodies: &[SpaceBody], query: &str) -> Result<Value, String> {
    let query = name_in_game(query);
    let body = match find(bodies, query, |b| b.id, |b| &b.name) {
        Match::One(body) => body,
        no_match => {
            // Such as Jupiter, which has no site of its own.
            let around = rows_around(bodies, |center| fold(center) == fold(query.trim()));
            if !around.is_empty() {
                return Ok(json!({ "orbited_by": around, "note": about_sites(bodies) }));
            }
            return Err(why_not_one(query, &no_match));
        }
    };
    let mut answer = compact(json!(body));
    if let Some(found) = body.launches.as_ref().filter(|l| !l.is_empty()) {
        answer["launches"] = launches(found);
    }
    let sites = body.sites.iter().map(|site| {
        let mut row = json!(site);
        let mut unknown = site.unknown.clone();
        unknown.extend(not_known(site).iter().map(|field| field.to_string()));
        unknown.sort_unstable();
        unknown.dedup();
        row["unknown"] = json!(unknown);
        compact(row)
    });
    answer["sites"] = sites.collect();
    let moons = rows_around(bodies, |center| center == body.name);
    if !moons.is_empty() {
        answer["orbited_by"] = json!(moons);
    }
    if rank(body) != 0 && !body.sites.is_empty() {
        answer["about_bases"] = json!(SURVEY_FIRST);
    }
    if body.sites.iter().any(|site| site.outpost.is_some()) {
        answer["about_outposts"] = json!(AT_SITES);
    } else if rank(body) == 0 && body.sites.iter().any(|site| is_free(site) != Some(false)) {
        let why = mod_version::warning(s).or(mod_version::why_missing(s));
        answer["about_outposts"] = json!(format!(
            "The price of a first base at each site is not known. {}",
            why.unwrap_or_default()
        ));
    }
    if answer.get("launches").is_some() || answer.get("mine_boost").is_some() {
        answer["about_launches"] = json!(LAUNCHES);
    }
    answer["note"] = json!(format!(
        "{} Outputs are per month, and leave out what is 0.",
        about_sites(bodies)
    ));
    Ok(answer)
}

/// Returns the bodies that orbit one for whose name `is_center` is true.
fn rows_around(bodies: &[SpaceBody], is_center: impl Fn(&str) -> bool) -> Vec<Value> {
    let is_around = |body: &&SpaceBody| body.orbits.as_deref().is_some_and(&is_center);
    bodies.iter().filter(is_around).map(row).collect()
}

fn why_not_one(query: &str, found: &Match<SpaceBody>) -> String {
    match found {
        Match::Many(names) => format!(
            "\"{query}\" matches several bodies: {}. Ask for one of these.",
            names.join(", ")
        ),
        Match::None(close) if !close.is_empty() => format!(
            "No body with sites for a base is named \"{query}\". Closest: {}.",
            close.join(", ")
        ),
        _ => format!("No body with sites for a base is named \"{query}\"."),
    }
}

/// Returns a body in one line: its sites are counted, and named by whether they are free.
fn row(body: &SpaceBody) -> Value {
    let mut row = compact(json!(body));
    let taken: Vec<Value> = body
        .sites
        .iter()
        .filter(|site| is_free(site) == Some(false))
        .map(|site| match &site.base {
            Some(base) => json!({
                "site": site.site,
                "base": base.name,
                "owner": site.base_owner.as_ref().map(|owner| &owner.name),
            }),
            None => json!({ "site": site.site, "base": "you know nothing else about it" }),
        })
        .collect();
    if let Some(found) = body.launches.as_ref().filter(|l| !l.is_empty()) {
        row["launches"] = launches(found);
    }
    row["sites"] = json!(body.sites.len());
    let free = body.sites.iter().filter(|site| is_free(site) == Some(true));
    let free: Vec<&str> = free.map(|site| site.site.as_str()).collect();
    if !free.is_empty() {
        row["free_sites"] = json!(free);
    }
    if !taken.is_empty() {
        row["taken"] = json!(taken);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../contract/samples/snapshot.json");

    fn sample() -> Snapshot {
        serde_json::from_str(SAMPLE).expect("the sample loads")
    }

    fn names(rows: &Value) -> Vec<&str> {
        let rows = rows.as_array().expect("a list").iter();
        rows.map(|row| row["name"].as_str().expect("a name"))
            .collect()
    }

    #[test]
    fn a_surveyed_body_without_prices_at_its_sites_says_why() {
        let mut s = sample();
        for body in s.space_bodies.iter_mut().flatten() {
            body.sites.iter_mut().for_each(|site| site.outpost = None);
        }
        s.mod_version = mod_version::OLD.to_string();
        let answer = get_space_bodies(&s, Some("Luna")).expect("an answer");
        let about = answer["about_outposts"].as_str().expect("a note");
        assert!(
            about.contains("not known") && about.contains("older"),
            "{about}"
        );
        // Without a survey there is another reason, which stands in `about_bases`.
        let answer = get_space_bodies(&s, Some("Mars")).expect("an answer");
        assert!(answer.get("about_outposts").is_none(), "{answer:#}");
    }

    #[test]
    fn a_free_site_is_called_free() {
        let answer = get_space_bodies(&sample(), Some("Luna")).expect("an answer");
        let sites = answer["sites"].as_array().expect("sites");
        let site = sites.iter().find(|s| s["site"] == "Peary Crater");
        assert_eq!(site.expect("a site")["outpost"]["cost"]["Boost"], 5.2);
        assert_eq!(site.expect("a site")["free"], true);
        for answer in [
            &answer,
            &get_space_bodies(&sample(), None).expect("an answer"),
        ] {
            let note = answer["note"].as_str().expect("a note");
            assert!(note.contains("nobody has a base there"), "{note}");
            assert!(!note.contains("do not call it free"), "{note}");
        }
    }

    /// The first site of Luna is taken by a base of which nothing else is known.
    fn with_a_base_that_is_not_known() -> Snapshot {
        let mut s = sample();
        let site = &mut s.space_bodies.as_mut().expect("bodies")[0].sites[0];
        (site.base, site.base_owner, site.free) = (None, None, Some(false));
        s
    }

    #[test]
    fn a_base_that_is_not_known_takes_its_site_and_nothing_more_is_said() {
        let s = with_a_base_that_is_not_known();
        let all = get_space_bodies(&s, None).expect("an answer");
        let luna = &all["bodies"][0];
        assert_eq!(
            luna["taken"],
            json!([{ "site": "Tycho Crater", "base": "you know nothing else about it" }])
        );
        assert_eq!(luna["free_sites"], json!(["Peary Crater"]));
        assert!(!all.to_string().contains("Tycho Station"));
        let one = get_space_bodies(&s, Some("Luna")).expect("an answer");
        let site = &one["sites"][0];
        assert_eq!(site["free"], false);
        assert_eq!(site.get("base_owner"), None);
        assert_eq!(site["unknown"], json!(["base", "base_owner"]));
        assert_eq!(one["sites"][1].get("unknown"), None, "a free one");
    }

    #[test]
    fn before_the_survey_no_site_is_called_free() {
        let all = get_space_bodies(&sample(), None).expect("an answer");
        assert_eq!(all["bodies"][1]["name"], "Mars");
        assert_eq!(all["bodies"][1].get("free_sites"), None);
        assert_eq!(
            is_free(&sample().space_bodies.expect("bodies")[1].sites[0]),
            None
        );
    }

    /// It writes `outpost` also where a hidden base stands.
    #[test]
    fn a_file_of_an_older_mod_calls_no_site_free() {
        let mut s = sample();
        for site in s
            .space_bodies
            .iter_mut()
            .flatten()
            .flat_map(|b| &mut b.sites)
        {
            site.free = None;
        }
        s.mod_version = mod_version::OLD.to_string();
        crate::older_files::list_what_is_missing(&mut s);
        for body in [None, Some("Luna")] {
            let answer = get_space_bodies(&s, body).expect("an answer");
            let note = answer["note"].as_str().expect("a note");
            assert!(note.contains("do not call it free"), "{note}");
            assert!(!answer.to_string().contains("free_sites"), "{answer:#}");
        }
        let luna = get_space_bodies(&s, Some("Luna")).expect("an answer");
        let unknown = json!(["base", "base_owner", "free"]);
        assert_eq!(luna["sites"][1]["unknown"], unknown);
        // The base that is known says it.
        assert_eq!(luna["sites"][0].get("unknown"), None);
        assert_eq!(
            is_free(&s.space_bodies.expect("bodies")[0].sites[0]),
            Some(false)
        );
    }

    #[test]
    fn lists_what_the_player_can_act_on_surveyed_bodies_first() {
        let answer = get_space_bodies(&sample(), None).expect("an answer");
        assert_eq!(
            names(&answer["bodies"]),
            ["Luna", "Mars", "Ceres", "Deimos", "Earth"]
        );
        assert_eq!(answer["bodies"][1]["survey_due"], "2027-12-20");
        assert_eq!(answer["bodies"][2]["unknown"], json!(["survey_due"]));
        assert_eq!(
            answer["bodies"][0]["taken"],
            json!([{ "site": "Tycho Crater", "base": "Tycho Station", "owner": "Humanity First" }])
        );
    }

    #[test]
    fn one_body_has_the_output_of_each_site_and_who_holds_it() {
        let answer = get_space_bodies(&sample(), Some("luna")).expect("an answer");
        assert_eq!(answer["sites"][0]["base_owner"]["name"], "Humanity First");
        assert_eq!(
            answer["sites"][1],
            json!({
                "site": "Peary Crater",
                "irradiated": false,
                "monthly_output": { "Metals": 3.2, "Water": 9.3 },
                "free": true,
                "outpost": { "cost": { "Boost": 5.2, "Money": 21.4 } },
            })
        );
    }

    #[test]
    fn a_body_that_is_not_surveyed_has_a_range() {
        let answer = get_space_bodies(&sample(), Some("Mars")).expect("an answer");
        assert_eq!(
            answer["sites"][0]["lowest_output"],
            json!({ "Metals": 4.0 })
        );
        assert_eq!(answer["sites"][0]["highest_output"]["Metals"], 19.0);
        assert_eq!(names(&answer["orbited_by"]), ["Deimos"]);
    }

    #[test]
    fn a_launch_has_its_cost_and_the_place_it_is_for() {
        let luna = get_space_bodies(&sample(), Some("Luna")).expect("an answer");
        assert_eq!(
            luna["launches"]["outpost"],
            json!({ "Boost": 5.2, "Money": 21.4 })
        );
        assert_eq!(luna["launches"]["platform"]["to"], "Low Lunar Orbit");
        assert_eq!(luna["mine_boost"], 18.42);
        let all = get_space_bodies(&sample(), None).expect("an answer");
        assert_eq!(
            all["bodies"][3]["launches"],
            json!({ "probe": { "Boost": 0.42, "Money": 1.5 } })
        );
    }

    /// The sample has an outpost on Luna without `days`.
    #[test]
    fn missing_days_can_mean_that_mission_control_was_not_up_to_date() {
        let all = get_space_bodies(&sample(), None).expect("an answer");
        let luna = get_space_bodies(&sample(), Some("Luna")).expect("an answer");
        for note in [&all["launches"], &luna["about_launches"]] {
            let note = note.as_str().expect("a note");
            for part in [
                "cannot pay",
                "too little free mission control",
                "up to date",
            ] {
                assert!(note.contains(part), "no {part:?} in {note}");
            }
        }
    }

    #[test]
    fn launches_that_were_not_read_are_unknown() {
        let titan = get_space_bodies(&sample(), Some("Titan")).expect("an answer");
        assert_eq!(titan["unknown"], json!(["launches", "mine_boost"]));
    }

    #[test]
    fn a_body_without_a_survey_says_why_a_base_has_no_price() {
        let about = |body| {
            let answer = get_space_bodies(&sample(), Some(body)).expect("an answer");
            answer.get("about_bases").cloned()
        };
        assert_eq!(about("Deimos"), Some(json!(SURVEY_FIRST)));
        assert_eq!(about("Mars"), Some(json!(SURVEY_FIRST)));
        assert_eq!(about("Luna"), None);
        assert_eq!(about("Earth"), None);
    }

    #[test]
    fn the_moon_is_luna() {
        for name in ["Moon", "the Moon", " THE MOON "] {
            let answer = get_space_bodies(&sample(), Some(name)).expect("an answer");
            assert_eq!(answer["name"], "Luna", "{name}");
        }
    }

    #[test]
    fn a_planet_without_sites_gives_its_moons() {
        let answer = get_space_bodies(&sample(), Some("saturn")).expect("an answer");
        assert_eq!(names(&answer["orbited_by"]), ["Titan"]);
    }

    #[test]
    fn long_lists_go_on_as_names() {
        let mut s = sample();
        let bodies = s.space_bodies.as_mut().expect("bodies");
        let deimos = bodies[3].clone();
        bodies.extend(std::iter::repeat_n(deimos, MOST_ROWS));
        let answer = get_space_bodies(&s, None).expect("an answer");
        assert_eq!(names(&answer["bodies"]).len(), MOST_ROWS);
        assert_eq!(answer["also_of_use"].as_array().map(Vec::len), Some(5));
    }

    #[test]
    fn a_file_without_bodies_says_that_nothing_is_known() {
        let mut s = sample();
        s.space_bodies = None;
        for (version, blames_the_mod) in [(mod_version::OLD, true), (mod_version::CURRENT, false)] {
            s.mod_version = version.to_string();
            let error = get_space_bodies(&s, None).expect_err("no answer");
            assert!(error.starts_with("Not known."), "{error}");
            assert_eq!(error.contains("older"), blames_the_mod, "{error}");
        }
    }
}
