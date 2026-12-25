//! Whether they would take a deal, and why.

use serde_json::{Value, json};

use super::LIKELY;
use super::deal::{Deal, facts};
use super::learned::in_words;
use super::market::Market;
use super::model::{OWN_ORG, least_part};
use super::their_orgs::seen_text;
use crate::rounding::round1;
use crate::trade_window::{COUNT, RESOURCES};

const TRY_BORDERLINE: &str = "Put it on the table as it is: a try in the window costs nothing until you confirm it. If they \
    accept, ask for a little more until they refuse, and take one step back. If they refuse, add to your side in small steps. \
    Confirm only if it is worth it to you.";
const TRY_REFUSED: &str = "A try in the window costs nothing until you confirm it, and this can be too careful. Start with less \
    than `to_make_it_likely` and add in small steps until they accept: that is the cheap side of the limit. \
    Confirm only if it is worth it to you.";

#[derive(Clone, Copy, PartialEq)]
enum Estimate {
    Refused,
    /// Something in the deal has no worth here.
    NotKnown,
    Likely,
    LikelyRefused,
    Borderline,
}

impl Market<'_> {
    pub(super) fn judge(&self, deal: &Deal) -> Value {
        let barriers = self.barriers(deal);
        let is_possible = barriers.is_empty();
        let price_can_help = barriers.rules.is_empty();
        let not_known = deal.not_known();
        let accepted = self.accepted(deal);
        // A deal that a rule refuses stays refused.
        let said = self.said(deal).filter(|_| is_possible);
        let mut why = barriers.texts();
        // The window can say the opposite of the count.
        if not_known.is_none() && said.is_none() {
            why.push(self.by_the_count(deal, is_possible));
        }
        if !deal.orgs.is_empty() || !deal.their_orgs.is_empty() {
            why.push(
                "Orgs and resources are counted apart, and the kind in which a side loses counts \
                 three times: set orgs against orgs."
                    .to_string(),
            );
        }
        let estimate = if !is_possible {
            Estimate::Refused
        } else if not_known.is_some() {
            Estimate::NotKnown
        } else if accepted >= LIKELY {
            Estimate::Likely
        } else if accepted <= 1.0 - LIKELY && !self.middle_accepts(deal) {
            Estimate::LikelyRefused
        } else {
            Estimate::Borderline
        };
        let mut answer = json!({
            "estimate": match estimate {
                Estimate::Refused => "refused",
                Estimate::NotKnown => not_known.as_deref().unwrap_or_default(),
                Estimate::Likely => "likely accepted",
                Estimate::LikelyRefused => "likely refused",
                Estimate::Borderline => "borderline",
            },
            "why": why,
            "worth_to_them": self.worth_to_them(deal),
        });
        if not_known.is_some() {
            answer["not_known"] = json!(
                "The numbers here are without it. Put the deal on the table: the window tells if they agree."
            );
            return answer;
        }
        if let Some(said) = said {
            answer["window_said"] = json!(format!(
                "Today they {} in the window: {}. The estimate goes by that.",
                if said.accepts { "accepted" } else { "refused" },
                in_words(said)
            ));
        } else if is_possible {
            answer["accepted_in"] = json!(self.part_in_words(accepted));
        }
        if price_can_help {
            let (name, changes) = match estimate {
                Estimate::Likely => self.room(deal),
                _ => self.changes(deal),
            };
            answer[name] = json!(changes);
        }
        match estimate {
            Estimate::Borderline => answer["try"] = json!(TRY_BORDERLINE),
            Estimate::LikelyRefused => answer["try"] = json!(TRY_REFUSED),
            _ => {}
        }
        answer
    }

    /// Returns what the middle case says of the deal.
    fn by_the_count(&self, deal: &Deal, is_possible: bool) -> String {
        match self.middle(deal).part {
            None => "They lose by their own count.".to_string(),
            Some(part) if part >= 1.0 && is_possible => {
                "You lose by the game's count, and then they always agree.".to_string()
            }
            Some(part) if part >= 1.0 => "You lose by the game's count.".to_string(),
            Some(part) => {
                let wants = self.range(|case| 100.0 * least_part(case.their_distrust));
                format!(
                    "They get {:.0}% of what both gain, and want at least this percentage: {wants}.",
                    100.0 * part
                )
            }
        }
    }

    /// Says in how many of the cases they accept. `accepted` is the weight of those, as a part of
    /// all.
    fn part_in_words(&self, accepted: f64) -> String {
        match self.learned {
            // Without answers, all cases weigh the same.
            None => format!(
                "{:.0} of {} combinations",
                accepted * self.cases.len() as f64,
                self.cases.len()
            ),
            Some(_) => format!(
                "{:.0}% of the combinations, by how well each fits what they answered",
                100.0 * accepted
            ),
        }
    }

    pub(super) fn worth_to_them(&self, deal: &Deal) -> Vec<String> {
        let mut items = Vec::new();
        for r in 0..COUNT {
            let net = deal.give[r] - deal.get[r];
            if net != 0.0 {
                let worth = self.range(|case| {
                    let value = case.them.value(r, net, 0.0);
                    if value < 0.0 {
                        value * case.their_distrust
                    } else {
                        value
                    }
                });
                let what = if net > 0.0 { "they get" } else { "they give" };
                items.push(format!(
                    "{what} {} {}: {worth}",
                    round1(net.abs()),
                    RESOURCES[r]
                ));
            }
        }
        for org in &deal.orgs {
            let worth = self.range(|case| case.them.org(&facts(org)));
            let project = match &org.project {
                Some(project) if !self.has_done(project) => ", more if its project is new to them",
                _ => "",
            };
            items.push(format!("they get {}: {worth}{project}", org.name));
        }
        for org in &deal.their_orgs {
            if let Some((seen, facts)) = org.seen.zip(org.facts()) {
                let worth =
                    self.range(|case| -case.them.org(&facts) * case.their_distrust * OWN_ORG);
                let seen = seen_text(self.s, seen, self.window.as_ref());
                items.push(format!("they give {}: {worth}; {seen}", org.name));
            }
        }
        items
    }

    fn has_done(&self, project: &str) -> bool {
        let done = self.them.completed_projects.iter().flatten();
        done.into_iter().any(|done| done == project)
    }
}
