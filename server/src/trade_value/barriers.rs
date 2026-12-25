//! Why the game refuses a deal whatever it is worth.

use super::deal::{Deal, facts};
use super::market::Market;
use super::model::{INCOME_LEFT, MOST_ORGS_MORE, OrgFacts};
use super::their_orgs::TheirOrg;
use crate::contract::OrgPlace;
use crate::rounding::round1;
use crate::trade_window::{BOOST, COUNT, RESOURCES, most_of_a_stock};

/// Returns why a side cannot let its orgs go, by `IsAgreementAcceptable`: it would lose too much of
/// an income, or mission control that it uses.
///
/// What counts is what the orgs bring and cost a month, those that the side gets less those that it
/// gives. `control` is its mission control, used and in all.
pub(super) fn cannot_let_go(
    come: &[OrgFacts],
    go: &[OrgFacts],
    their_income: &[Option<f64>; COUNT],
    control: Option<(f64, f64)>,
) -> Vec<String> {
    let mut why = Vec::new();
    let net = |of: &dyn Fn(&OrgFacts) -> f64| {
        come.iter().map(of).sum::<f64>() - go.iter().map(of).sum::<f64>()
    };
    let change = net(&|org| org.mission_control);
    if let Some((used, all)) =
        control.filter(|(used, all)| change < 0.0 && all - used + change < 0.0)
    {
        why.push(format!(
            "They use {} of {} mission control and would lose {}.",
            round1(used),
            round1(all),
            round1(-change)
        ));
    }
    for r in 0..COUNT {
        let change = net(&|org| org.income[r]);
        if let Some(income) = their_income[r].filter(|_| change < 0.0)
            && (income <= 0.0 || (income + change) / income < INCOME_LEFT)
        {
            why.push(format!(
                "The orgs would cost them {} {} a month of {}, more than they let go.",
                round1(-change),
                RESOURCES[r],
                round1(income)
            ));
        }
    }
    why
}

/// Why a deal is refused whatever it is worth.
pub(super) struct Barriers {
    /// Reasons that another amount of the same resource can remove.
    amounts: Vec<String>,
    /// Reasons that stay at any price.
    pub(super) rules: Vec<String>,
}

impl Barriers {
    pub(super) fn is_empty(&self) -> bool {
        self.amounts.is_empty() && self.rules.is_empty()
    }

    pub(super) fn texts(self) -> Vec<String> {
        [self.amounts, self.rules].concat()
    }
}

impl Market<'_> {
    /// Returns why the game refuses a deal whatever it is worth.
    pub(super) fn barriers(&self, deal: &Deal) -> Barriers {
        Barriers {
            amounts: self.above_a_stock(deal),
            rules: self.against_a_rule(deal),
        }
    }

    fn above_a_stock(&self, deal: &Deal) -> Vec<String> {
        let mut why = Vec::new();
        for r in 0..COUNT {
            if deal.give[r] > self.stock[r] {
                why.push(format!(
                    "You have only {} {}.",
                    round1(self.stock[r]),
                    RESOURCES[r]
                ));
            }
            if self.is_too_much(deal, r) {
                why.push(match self.their_stock[r] {
                    _ if self.window_limit(r).is_some() => format!(
                        "They give at most {} {}, by the open window.",
                        self.limit(r),
                        RESOURCES[r]
                    ),
                    Some(stock) => format!(
                        "They give at most {} {}: {}% of their {}{}.",
                        self.limit(r),
                        RESOURCES[r],
                        round1(100.0 * most_of_a_stock(r)),
                        round1(stock),
                        if r == BOOST {
                            ", and it can be less"
                        } else {
                            ""
                        }
                    ),
                    None => format!("Their stock of {} is hidden.", RESOURCES[r]),
                });
            }
        }
        why
    }

    fn against_a_rule(&self, deal: &Deal) -> Vec<String> {
        let mut why = Vec::new();
        if deal.their_orgs.len() > deal.orgs.len() + MOST_ORGS_MORE {
            why.push(format!(
                "They give at most {MOST_ORGS_MORE} orgs more than they get."
            ));
        }
        if let Some(window) = &self.window {
            let theirs = deal.their_orgs.iter().filter_map(|org| org.seen);
            let theirs = theirs.filter(|seen| window.lists(seen.org.id) == Some(false));
            why.extend(theirs.map(|seen| {
                format!(
                    "{} is not on offer now: the open window does not list it.",
                    seen.org.name
                )
            }));
            let own = deal.orgs.iter().filter(|org| org.place != OrgPlace::Market);
            let own = own.filter(|org| window.lists_own(org.id) == Some(false));
            why.extend(own.map(|org| {
                format!(
                    "{} cannot go to them now: the open window does not list it.",
                    org.name
                )
            }));
        }
        let come: Vec<OrgFacts> = deal.orgs.iter().map(|org| facts(org)).collect();
        let go: Vec<OrgFacts> = deal.their_orgs.iter().filter_map(TheirOrg::facts).collect();
        let control = self.them.mission_control_used;
        let control = control.zip(self.them.mission_control_capacity);
        why.extend(cannot_let_go(&come, &go, &self.their_income, control));
        let market = deal.orgs.iter().filter(|org| org.place == OrgPlace::Market);
        why.extend(market.map(|org| format!("{} is on your market: buy it first.", org.name)));
        why
    }
}
